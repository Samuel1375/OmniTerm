//! FTP sem criptografia, nos modos passivo e ativo.
use super::{files::*, Share};
use std::{io::SeekFrom, net::{IpAddr, SocketAddr}, sync::Arc, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt}, net::{TcpListener, TcpStream}, time::timeout};

enum Data { None, Passive(TcpListener), Active(SocketAddr) }
struct Ftp { s: TcpStream, a: SocketAddr, sh: Arc<Share>, buf: Vec<u8>, cwd: String, data: Data, rest: u64, from: Option<String> }

pub(super) async fn client(s: TcpStream, a: SocketAddr, sh: Arc<Share>) {
    let _ = Ftp { s, a, sh, buf: vec![], cwd: "/".into(), data: Data::None, rest: 0, from: None }.run().await;
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
fn long(f: &Entry, write: bool) -> String {
    let (y, m, d, h, mi, _) = date(f.mtime);
    let when = if (0..180 * 86400).contains(&(crate::now() - f.mtime)) { format!("{h:02}:{mi:02}") } else { format!("{y:>5}") };
    let w = if write { 'w' } else { '-' };
    format!("{} 1 ftp ftp {:>12} {} {d:>2} {when} {}\r\n", if f.dir { format!("dr{w}xr-xr-x") } else { format!("-r{w}-r--r--") }, f.size, MONTHS[m - 1], f.name)
}
fn stamp(t: i64) -> String { let (y, m, d, h, mi, s) = date(t); format!("{y:04}{m:02}{d:02}{h:02}{mi:02}{s:02}") }

impl Ftp {
    async fn say(&mut self, t: &str) -> std::io::Result<()> { timeout(Duration::from_secs(30), self.s.write_all(format!("{t}\r\n").as_bytes())).await? }
    async fn line(&mut self, wait: u64) -> std::io::Result<Option<String>> {
        loop {
            if let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
                let l: Vec<u8> = self.buf.drain(..=i).filter(|b| *b != b'\r' && *b != b'\n').collect();
                return Ok(Some(String::from_utf8_lossy(&l).into_owned()));
            }
            let mut b = [0u8; 1024];
            let n = timeout(Duration::from_secs(wait), self.s.read(&mut b)).await??;
            if n == 0 || self.buf.len() > 8192 { return Ok(None); }
            self.buf.extend_from_slice(&b[..n]);
        }
    }
    async fn run(&mut self) -> std::io::Result<()> {
        let ip = self.a.ip();
        self.say("220 OmniTerm FTP").await?;
        let (mut user, mut inside, mut tries) = (String::new(), false, 0);
        loop {
            let Some(l) = self.line(if inside { 600 } else { 60 }).await? else { return Ok(()) };
            let (cmd, arg) = l.split_once(' ').unwrap_or((&l, ""));
            let cmd = cmd.trim_start_matches(|c: char| !c.is_ascii_alphabetic()).to_ascii_uppercase();
            match cmd.as_str() {
                "QUIT" => return self.say("221 Ate logo").await,
                "USER" => { user = arg.into(); inside = false; self.say("331 Informe a senha").await?; }
                "PASS" if self.sh.cfg.anonymous || self.sh.login(&user, arg, ip) => { inside = true; self.sh.log.add(format!("{ip} entrou")); self.say("230 Acesso liberado").await?; }
                "PASS" => { tries += 1; tokio::time::sleep(Duration::from_secs(1)).await; self.say("530 Usuario ou senha incorretos").await?; if tries >= 3 { return Ok(()); } }
                "SYST" => self.say("215 UNIX Type: L8").await?,
                "FEAT" => self.say("211-Recursos:\r\n EPSV\r\n EPRT\r\n MDTM\r\n MLST type*;size*;modify*;\r\n REST STREAM\r\n SIZE\r\n UTF8\r\n211 Fim").await?,
                "OPTS" => self.say("200 OK").await?,
                "NOOP" | "ALLO" => self.say("200 OK").await?,
                "AUTH" | "PBSZ" | "PROT" => self.say("502 Sem suporte a TLS").await?,
                _ if !inside => self.say("530 Entre com USER e PASS").await?,
                _ => self.command(&cmd, arg).await?,
            }
        }
    }
    fn path(&self, arg: &str) -> std::io::Result<String> { join(&self.cwd, arg).ok_or_else(denied) }

    async fn command(&mut self, cmd: &str, arg: &str) -> std::io::Result<()> {
        let ip = self.a.ip();
        // REST vale para a próxima transferência, mesmo com PASV ou PORT no meio
        let rest = if ["PASV", "EPSV", "PORT", "EPRT", "TYPE"].contains(&cmd) { self.rest } else { std::mem::take(&mut self.rest) };
        let from = self.from.take();
        if ["STOR", "APPE", "DELE", "RMD", "XRMD", "MKD", "XMKD", "RNFR", "RNTO"].contains(&cmd) && !self.sh.cfg.write { self.data = Data::None; return self.say("550 Servidor so de leitura").await; }
        match cmd {
            "PWD" | "XPWD" => { let t = format!("257 \"{}\"", self.cwd); self.say(&t).await }
            "CWD" | "XCWD" | "CDUP" | "XCUP" => match self.path(if cmd.contains("CUP") || cmd == "CDUP" { ".." } else { arg }).and_then(|v| self.sh.root().existing(&v).map(|p| (v, p.is_dir()))) {
                Ok((v, true)) => { self.cwd = v; self.say("250 OK").await }
                _ => self.say("550 Pasta nao encontrada").await,
            },
            "TYPE" | "MODE" | "STRU" => self.say(if (cmd == "MODE" && !arg.eq_ignore_ascii_case("S")) || (cmd == "STRU" && !arg.eq_ignore_ascii_case("F")) { "504 Sem suporte" } else { "200 OK" }).await,
            "REST" => match arg.trim().parse() { Ok(n) => { self.rest = n; self.say("350 OK").await } Err(_) => self.say("501 Posicao invalida").await },
            "PASV" | "EPSV" => {
                let local = self.s.local_addr()?.ip();
                let l = TcpListener::bind((local, 0)).await?;
                let p = l.local_addr()?.port();
                self.data = Data::Passive(l);
                let t = match local { IpAddr::V4(v) if cmd == "PASV" => { let o = v.octets(); format!("227 Entering Passive Mode ({},{},{},{},{},{})", o[0], o[1], o[2], o[3], p >> 8, p & 255) } _ => format!("229 Entering Extended Passive Mode (|||{p}|)") };
                self.say(&t).await
            }
            "PORT" | "EPRT" => {
                let to = if cmd == "PORT" {
                    let n: Vec<u8> = arg.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if let [a, b, c, d, h, l] = n[..] { Some(SocketAddr::from(([a, b, c, d], (h as u16) << 8 | l as u16))) } else { None }
                } else { let v: Vec<&str> = arg.split('|').collect(); if v.len() == 5 { v[2].parse().ok().zip(v[3].parse().ok()).map(|(i, p): (IpAddr, u16)| SocketAddr::new(i, p)) } else { None } };
                // só para o próprio cliente: não serve de ponte para atacar outro endereço
                match to.filter(|t| t.ip() == ip && t.port() >= 1024) { Some(t) => { self.data = Data::Active(t); self.say("200 OK").await } None => self.say("501 Endereco recusado").await }
            }
            "LIST" | "NLST" | "MLSD" => {
                // "ls -la" chega como opção, não como pasta
                let dir = arg.split_whitespace().skip_while(|x| x.starts_with('-')).collect::<Vec<_>>().join(" ");
                let list = self.path(&dir).and_then(|v| self.sh.root().list(&v));
                let Ok(list) = list else { self.data = Data::None; return self.say("550 Pasta nao encontrada").await };
                let w = self.sh.cfg.write;
                let t: String = list.iter().map(|f| match cmd {
                    "LIST" => long(f, w),
                    "NLST" => format!("{}\r\n", f.name),
                    _ => format!("type={};size={};modify={}; {}\r\n", if f.dir { "dir" } else { "file" }, f.size, stamp(f.mtime), f.name),
                }).collect();
                let Some(mut d) = self.open().await? else { return Ok(()) };
                let ok = copy(&mut t.as_bytes(), &mut d).await.is_ok() && d.shutdown().await.is_ok();
                self.say(if ok { "226 Fim da lista" } else { "426 Transferencia interrompida" }).await
            }
            "SIZE" | "MDTM" | "MLST" => match self.path(arg).and_then(|v| Ok((self.sh.root().existing(&v)?.metadata()?, v))) {
                Ok((m, v)) if cmd == "MLST" => { let t = format!("250-Item\r\n type={};size={};modify={}; {v}\r\n250 Fim", if m.is_dir() { "dir" } else { "file" }, m.len(), stamp(mtime(&m))); self.say(&t).await }
                Ok((m, _)) if m.is_file() => { let t = if cmd == "SIZE" { format!("213 {}", m.len()) } else { format!("213 {}", stamp(mtime(&m))) }; self.say(&t).await }
                _ => self.say("550 Arquivo nao encontrado").await,
            },
            "RETR" => {
                let f = match self.path(arg).and_then(|v| Ok((self.sh.root().existing(&v)?, v))) { Ok((p, v)) if p.is_file() => tokio::fs::File::open(p).await.map(|f| (f, v)), _ => Err(denied()) };
                let Ok((mut f, v)) = f else { self.data = Data::None; return self.say("550 Arquivo nao encontrado").await };
                f.seek(SeekFrom::Start(rest)).await?;
                let Some(mut d) = self.open().await? else { return Ok(()) };
                let r = match copy(&mut f, &mut d).await { Ok(n) => d.shutdown().await.map(|_| n), x => x };
                self.end(r, &format!("baixou {v}"), &format!("download de {v} interrompido")).await
            }
            "STOR" | "APPE" => {
                let t = self.path(arg).and_then(|v| Ok((self.sh.root().target(&v)?, v)));
                let Ok((p, v)) = t else { self.data = Data::None; return self.say("550 Nome ou pasta invalida").await };
                // continuação grava direto; arquivo novo só troca o antigo quando chega inteiro
                let r = if cmd == "APPE" || rest > 0 {
                    let mut f = match tokio::fs::OpenOptions::new().write(true).create(cmd == "APPE").truncate(false).open(&p).await { Ok(f) => f, Err(_) => { self.data = Data::None; return self.say("550 Nao foi possivel gravar").await } };
                    if cmd == "APPE" { f.seek(SeekFrom::End(0)).await?; } else { f.set_len(rest).await?; f.seek(SeekFrom::Start(rest)).await?; }
                    let Some(mut d) = self.open().await? else { return Ok(()) };
                    copy(&mut d, &mut f).await
                } else {
                    let (part, mut f) = match Partial::create(p).await { Ok(x) => x, Err(_) => { self.data = Data::None; return self.say("550 Nao foi possivel gravar").await } };
                    let Some(mut d) = self.open().await? else { return Ok(()) };
                    match copy(&mut d, &mut f).await { Ok(n) => part.finish(f).await.map(|_| n), x => x }
                };
                self.end(r, &format!("enviou {v}"), &format!("envio de {v} interrompido")).await
            }
            "DELE" | "RMD" | "XRMD" => match self.path(arg).and_then(|v| { let p = self.sh.root().target(&v)?; if cmd == "DELE" { std::fs::remove_file(p) } else { std::fs::remove_dir(p) }.map(|_| v) }) {
                Ok(v) => { self.sh.log.add(format!("{ip} apagou {v}")); self.say("250 Apagado").await }
                Err(_) => self.say("550 Nao foi possivel apagar").await,
            },
            "MKD" | "XMKD" => match self.path(arg).and_then(|v| std::fs::create_dir(self.sh.root().target(&v)?).map(|_| v)) {
                Ok(v) => { self.sh.log.add(format!("{ip} criou a pasta {v}")); let t = format!("257 \"{v}\""); self.say(&t).await }
                Err(_) => self.say("550 Nao foi possivel criar").await,
            },
            "RNFR" => match self.path(arg).and_then(|v| self.sh.root().existing(&v).map(|_| v)) { Ok(v) => { self.from = Some(v); self.say("350 Informe o nome novo").await } Err(_) => self.say("550 Nao encontrado").await },
            "RNTO" => {
                let r = from.ok_or_else(denied).and_then(|f| { let v = self.path(arg)?; let (a, b) = (self.sh.root().target(&f)?, self.sh.root().target(&v)?); if b.exists() { return Err(denied()); } std::fs::rename(a, b).map(|_| (f, v)) });
                match r { Ok((f, v)) => { self.sh.log.add(format!("{ip} renomeou {f} para {v}")); self.say("250 Renomeado").await } Err(_) => self.say("553 Nao foi possivel renomear").await }
            }
            "ABOR" => { self.data = Data::None; self.say("226 OK").await }
            _ => self.say("502 Comando sem suporte").await,
        }
    }
    /// Abre a conexão de dados. `None` = não abriu e o cliente já foi avisado.
    async fn open(&mut self) -> std::io::Result<Option<TcpStream>> {
        let ip = self.a.ip();
        let data = std::mem::replace(&mut self.data, Data::None);
        if matches!(data, Data::None) { self.say("425 Use PASV ou PORT antes").await?; return Ok(None); }
        self.say("150 Abrindo a conexao de dados").await?;
        let r = timeout(Duration::from_secs(20), async { match data {
            Data::Passive(l) => loop { let (s, a) = l.accept().await?; if a.ip() == ip { return Ok(s); } },
            Data::Active(a) => TcpStream::connect(a).await,
            Data::None => Err(denied()),
        } }).await;
        match r { Ok(Ok(s)) => Ok(Some(s)), _ => { self.sh.log.add(format!("{ip}: a conexão de dados não abriu (firewall ou modo passivo/ativo)")); self.say("425 A conexao de dados nao abriu").await?; Ok(None) } }
    }
    async fn end(&mut self, r: std::io::Result<u64>, ok: &str, bad: &str) -> std::io::Result<()> {
        let ip = self.a.ip();
        match r {
            Ok(n) => { self.sh.log.add(format!("{ip} {ok} ({})", human(n))); self.say("226 Transferencia concluida").await }
            Err(_) => { self.sh.log.add(format!("{ip}: {bad}")); self.say("426 Transferencia interrompida").await }
        }
    }
}
