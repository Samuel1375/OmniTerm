//! Telnet: pede usuário e senha e entrega o terminal. Tudo passa legível pela rede.
use super::{shell::Shell, Share};
use std::{collections::VecDeque, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, time::timeout};

const IAC: u8 = 255; const DO: u8 = 253; const WILL: u8 = 251; const SB: u8 = 250; const SE: u8 = 240;
const ECHO: u8 = 1; const SGA: u8 = 3; const NAWS: u8 = 31;

/// Separa o que foi digitado dos comandos do protocolo.
#[derive(Default)]
struct Parser { part: Vec<u8>, cr: bool, size: Option<(u16, u16)> }
impl Parser {
    fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        let mut d = std::mem::take(&mut self.part);
        d.extend_from_slice(data);
        let (mut out, mut i) = (vec![], 0);
        while i < d.len() {
            if d[i] != IAC {
                // Enter chega como CR, CR LF ou CR NUL
                if !(self.cr && (d[i] == b'\n' || d[i] == 0)) { out.push(d[i]); }
                self.cr = d[i] == b'\r';
                i += 1;
                continue;
            }
            let Some(&c) = d.get(i + 1) else { break };
            match c {
                IAC => { out.push(IAC); i += 2; }
                251..=254 => { if d.len() < i + 3 { break; } i += 3; }
                SB => {
                    let Some(end) = d[i + 2..].windows(2).position(|w| w == [IAC, SE]) else { if d.len() - i > 1024 { i = d.len(); } break };
                    let b = &d[i + 2..i + 2 + end];
                    if b.first() == Some(&NAWS) {
                        let mut v = vec![];
                        let mut it = b[1..].iter();
                        while let Some(x) = it.next() { v.push(*x); if *x == IAC { it.next(); } }
                        if let [a, b, c, e] = v[..] { self.size = Some((u16::from_be_bytes([a, b]), u16::from_be_bytes([c, e]))); }
                    }
                    i += end + 4;
                }
                _ => i += 2,
            }
        }
        self.part = d[i..].to_vec();
        out
    }
}

struct Conn { s: TcpStream, p: Parser, typed: VecDeque<u8> }
impl Conn {
    async fn line(&mut self, prompt: &str, echo: bool) -> std::io::Result<Option<String>> {
        self.s.write_all(prompt.as_bytes()).await?;
        let mut l: Vec<u8> = vec![];
        loop {
            while let Some(b) = self.typed.pop_front() { match b {
                b'\r' | b'\n' => { self.s.write_all(b"\r\n").await?; return Ok(Some(String::from_utf8_lossy(&l).into_owned())); }
                8 | 127 => if l.pop().is_some() { while l.last().is_some_and(|b| b & 0xC0 == 0x80) { l.pop(); } if echo { self.s.write_all(b"\x08 \x08").await?; } },
                3 | 4 => return Ok(None),
                b if b >= 32 && l.len() < 200 => { l.push(b); if echo { self.s.write_all(&[b]).await?; } }
                _ => {}
            } }
            let mut b = [0u8; 512];
            let n = self.s.read(&mut b).await?;
            if n == 0 { return Ok(None); }
            self.typed.extend(self.p.feed(&b[..n]));
        }
    }
}

pub(super) async fn client(s: TcpStream, a: SocketAddr, sh: Arc<Share>) {
    let ip = a.ip();
    let mut c = Conn { s, p: Parser::default(), typed: VecDeque::new() };
    let login = async {
        c.s.write_all(&[IAC, WILL, ECHO, IAC, WILL, SGA, IAC, DO, NAWS]).await.ok()?;
        c.s.write_all(b"OmniTerm Telnet\r\n\r\n").await.ok()?;
        for _ in 0..3 {
            let user = c.line("login: ", true).await.ok()??;
            let pass = c.line("Password: ", false).await.ok()??;
            if sh.login(user.trim(), &pass, ip) { return Some(()); }
            tokio::time::sleep(Duration::from_secs(1)).await;
            c.s.write_all("Usuário ou senha incorretos\r\n\r\n".as_bytes()).await.ok()?;
        }
        None
    };
    if !matches!(timeout(Duration::from_secs(120), login).await, Ok(Some(()))) { return; }
    let mut size = c.p.size.take().unwrap_or((80, 24));
    if size.0 == 0 || size.1 == 0 { size = (80, 24); }
    let mut t = match Shell::open(&sh.cfg.shell, size) { Ok(t) => t, Err(m) => { let _ = c.s.write_all(format!("{m}\r\n").as_bytes()).await; return; } };
    sh.log.add(format!("{ip} abriu o terminal"));
    let (mut r, mut w) = c.s.into_split();
    let keys = t.keys.clone();
    if !c.typed.is_empty() { keys.data(c.typed.into()); }
    let input = async {
        let mut b = [0u8; 4096];
        loop {
            match r.read(&mut b).await { Ok(0) | Err(_) => return, Ok(n) => { let d = c.p.feed(&b[..n]); if let Some((c, r)) = c.p.size.take() { keys.size(c, r); } if !d.is_empty() { keys.data(d); } } }
        }
    };
    let output = async {
        while let Some(d) = t.read().await {
            let mut v = Vec::with_capacity(d.len());
            for b in d { v.push(b); if b == IAC { v.push(IAC); } }
            if w.write_all(&v).await.is_err() { return; }
        }
    };
    tokio::select! { _ = input => {} _ = output => {} }
    sh.log.add(format!("{ip} saiu do terminal"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separa_digitacao_de_protocolo() {
        let mut p = Parser::default();
        assert_eq!(p.feed(&[b'a', IAC, DO]), b"a");
        assert_eq!(p.feed(&[ECHO, b'\r', 0, b'b', b'\r', b'\n', IAC, IAC]), [b'\r', b'b', b'\r', IAC]);
        assert_eq!(p.feed(&[IAC, SB, NAWS, 0, 120, 0]), b"");
        assert_eq!(p.feed(&[40, IAC, SE, b'c']), b"c");
        assert_eq!(p.size, Some((120, 40)));
    }
}
