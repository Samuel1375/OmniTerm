//! TFTP (RFC 1350) com blksize, timeout e tsize. O protocolo não tem senha.
use super::{files::*, Client, Share};
use std::{collections::HashSet, net::{Ipv4Addr, SocketAddr}, sync::{Arc, Mutex}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::UdpSocket, task::JoinSet, time::timeout};

const RETRY: usize = 6;
type Active = Arc<Mutex<HashSet<SocketAddr>>>;
struct Busy(SocketAddr, Active);
impl Drop for Busy { fn drop(&mut self) { self.1.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.0); } }

pub(super) async fn run(s: UdpSocket, ip: Ipv4Addr, sh: Arc<Share>) {
    let (mut set, active, mut b) = (JoinSet::new(), Active::default(), vec![0u8; 2048]);
    loop {
        tokio::select! {
            r = s.recv_from(&mut b) => {
                let Ok((n, a)) = r else { tokio::time::sleep(Duration::from_millis(20)).await; continue };
                // pedido repetido do mesmo cliente não abre outra transferência
                if n < 4 || b[0] != 0 || !(b[1] == 1 || b[1] == 2) || set.len() >= super::MAX_CLIENTS || !active.lock().unwrap().insert(a) { continue; }
                let (busy, c, sh, req) = (Busy(a, active.clone()), Client::new(&sh.log), sh.clone(), b[..n].to_vec());
                set.spawn(async move { let _keep = (busy, c); let _ = transfer(ip, a, &req, &sh).await; });
            }
            Some(_) = set.join_next(), if !set.is_empty() => {}
        }
    }
}

struct Peer { s: UdpSocket, wait: Duration, buf: Vec<u8> }
impl Peer {
    async fn error(&self, code: u8, m: &str) { let mut p = vec![0, 5, 0, code]; p.extend(m.as_bytes()); p.push(0); let _ = self.s.send(&p).await; }
    /// Envia e espera a resposta certa, repetindo se ela não vier.
    async fn ask(&mut self, p: &[u8], op: u8, block: u16) -> std::io::Result<usize> {
        for _ in 0..RETRY {
            self.s.send(p).await?;
            let end = tokio::time::Instant::now() + self.wait;
            while let Ok(r) = tokio::time::timeout_at(end, self.s.recv(&mut self.buf)).await {
                let n = r?;
                if n < 4 || self.buf[0] != 0 { continue; }
                if self.buf[1] == 5 { return Err(std::io::ErrorKind::ConnectionAborted.into()); }
                if self.buf[1] == op && self.buf[2..4] == block.to_be_bytes() { return Ok(n); }
            }
        }
        Err(std::io::ErrorKind::TimedOut.into())
    }
}

async fn transfer(ip: Ipv4Addr, a: SocketAddr, req: &[u8], sh: &Share) -> std::io::Result<()> {
    let s = UdpSocket::bind((ip, 0)).await?;
    s.connect(a).await?;
    let f: Vec<String> = req[2..].split(|b| *b == 0).map(|b| String::from_utf8_lossy(b).into_owned()).collect();
    let (put, name) = (req[1] == 2, f[0].clone());
    let mut p = Peer { s, wait: Duration::from_secs(3), buf: vec![0; 65600] };
    if !f.get(1).is_some_and(|m| m.eq_ignore_ascii_case("octet") || m.eq_ignore_ascii_case("netascii")) { p.error(4, "modo sem suporte").await; return Ok(()); }
    let opt = |k: &str| f[2..].chunks(2).find(|c| c.len() == 2 && c[0].eq_ignore_ascii_case(k)).and_then(|c| c[1].parse::<u64>().ok());
    let (who, v) = (a.ip(), join("/", &name));
    let mut oack = vec![0u8, 6];
    let add = |o: &mut Vec<u8>, k: &str, v: u64| { o.extend(k.as_bytes()); o.push(0); o.extend(v.to_string().as_bytes()); o.push(0); };
    let mut size = 512usize;
    if let Some(n) = opt("blksize").filter(|n| *n >= 8) { size = n.min(65464) as usize; add(&mut oack, "blksize", size as u64); }
    if let Some(n) = opt("timeout").filter(|n| (1..=255).contains(n)) { p.wait = Duration::from_secs(n); add(&mut oack, "timeout", n); }

    if put {
        if !sh.cfg.write { sh.log.add(format!("{who} tentou enviar {name}, mas o envio está desligado")); p.error(2, "servidor so de leitura").await; return Ok(()); }
        let to = v.as_deref().ok_or_else(denied).and_then(|v| sh.root().target(v));
        let (part, mut file) = match match to { Ok(t) => Partial::create(t).await, Err(x) => Err(x) } { Ok(x) => x, Err(_) => { p.error(2, "nao foi possivel gravar").await; return Ok(()); } };
        if let Some(n) = opt("tsize") { add(&mut oack, "tsize", n); }
        let mut reply = if oack.len() > 2 { oack } else { vec![0, 4, 0, 0] };
        let (mut block, mut total) = (1u16, 0u64);
        let r = loop {
            let n = match p.ask(&reply, 3, block).await { Ok(n) => n - 4, Err(x) => break Err(x) };
            if let Err(x) = file.write_all(&p.buf[4..4 + n]).await { p.error(3, "erro ao gravar").await; break Err(x); }
            total += n as u64;
            reply = [&[0, 4][..], &block.to_be_bytes()].concat();
            if n < size { break Ok(()); }
            block = block.wrapping_add(1);
        };
        let r = match r { Ok(()) => { let r = part.finish(file).await; if r.is_err() { p.error(3, "erro ao gravar").await; } r } x => x };
        if r.is_ok() {
            p.s.send(&reply).await?;
            // se a última confirmação se perder, o cliente repete o último bloco
            while let Ok(Ok(_)) = timeout(p.wait, p.s.recv(&mut p.buf)).await { let _ = p.s.send(&reply).await; }
        }
        sh.log.add(if r.is_ok() { format!("{who} enviou {name} ({})", human(total)) } else { format!("{who}: envio de {name} interrompido") });
        return Ok(());
    }

    let path = v.as_deref().ok_or_else(denied).and_then(|v| sh.root().existing(v)).ok().filter(|p| p.is_file());
    let Some(mut file) = (match path { Some(x) => tokio::fs::File::open(x).await.ok(), None => None }) else { sh.log.add(format!("{who} pediu {name}, que não existe")); p.error(1, "arquivo nao encontrado").await; return Ok(()); };
    if opt("tsize").is_some() { add(&mut oack, "tsize", file.metadata().await?.len()); }
    let (mut block, mut total) = (0u16, 0u64);
    let r = async {
        if oack.len() > 2 { p.ask(&oack, 4, 0).await?; }
        loop {
            block = block.wrapping_add(1);
            let mut d = [&[0, 3][..], &block.to_be_bytes()].concat();
            let n = (&mut file).take(size as u64).read_to_end(&mut d).await?;
            p.ask(&d, 4, block).await?;
            total += n as u64;
            if n < size { return std::io::Result::Ok(()); }
        }
    }.await;
    sh.log.add(if r.is_ok() { format!("{who} baixou {name} ({})", human(total)) } else { format!("{who}: download de {name} interrompido") });
    Ok(())
}
