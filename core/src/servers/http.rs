//! HTTP só de leitura: lista a pasta e entrega arquivos, um pedido por conexão.
use super::{files::*, Share};
use base64::Engine;
use std::{io::SeekFrom, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt}, net::TcpStream, time::timeout};

pub(super) async fn client(mut s: TcpStream, a: SocketAddr, sh: Arc<Share>) {
    let mut head = vec![];
    let read = async {
        let mut b = [0u8; 2048];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = s.read(&mut b).await.ok()?;
            if n == 0 || head.len() > 16 * 1024 { return None; }
            head.extend_from_slice(&b[..n]);
        }
        Some(())
    };
    if !matches!(timeout(Duration::from_secs(15), read).await, Ok(Some(()))) { return; }
    let _ = answer(&mut s, &String::from_utf8_lossy(&head), a, &sh).await;
    let _ = timeout(Duration::from_secs(5), s.shutdown()).await;
}

async fn send(s: &mut TcpStream, status: &str, extra: &str, body: &str, head: bool) -> std::io::Result<()> {
    let h = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n{extra}\r\n", body.len());
    s.write_all(h.as_bytes()).await?;
    if !head { s.write_all(body.as_bytes()).await?; }
    Ok(())
}
fn page(title: &str, body: &str) -> String {
    format!("<!doctype html><html lang=\"pt-BR\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title><style>body{{font:15px system-ui,sans-serif;margin:2em auto;max-width:60em;padding:0 1em;color-scheme:light dark}}table{{width:100%;border-collapse:collapse}}td,th{{text-align:left;padding:.35em .6em;border-bottom:1px solid #8884}}td+td{{white-space:nowrap}}</style><h1>{title}</h1>{body}</html>")
}

async fn answer(s: &mut TcpStream, head: &str, a: SocketAddr, sh: &Share) -> std::io::Result<()> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, url) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let header = |k: &str| head.split("\r\n").skip(1).filter_map(|l| l.split_once(':')).find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim());
    let only_head = method == "HEAD";
    if method != "GET" && !only_head { return send(s, "405 Method Not Allowed", "Allow: GET, HEAD\r\n", &page("Só leitura", "<p>Este servidor só entrega arquivos."), false).await; }
    if !sh.cfg.anonymous {
        let ok = header("authorization").and_then(|v| v.split_once(' ')).filter(|(k, _)| k.eq_ignore_ascii_case("basic"))
            .and_then(|(_, v)| base64::engine::general_purpose::STANDARD.decode(v.trim()).ok()).and_then(|b| String::from_utf8(b).ok())
            .is_some_and(|t| t.split_once(':').is_some_and(|(u, p)| sh.login(u, p, a.ip())));
        if !ok { return send(s, "401 Unauthorized", "WWW-Authenticate: Basic realm=\"OmniTerm\", charset=\"UTF-8\"\r\n", &page("Acesso restrito", "<p>Informe o usuário e a senha."), only_head).await; }
    }
    let raw = decode(url.split(['?', '#']).next().unwrap_or(""));
    let Some(v) = raw.as_deref().and_then(|p| join("/", p)) else { return send(s, "400 Bad Request", "", &page("Pedido inválido", ""), only_head).await };
    let missing = || page("Não encontrado", "<p>O arquivo ou a pasta não existe.");
    let Ok(p) = sh.root().existing(&v) else { return send(s, "404 Not Found", "", &missing(), only_head).await };
    if p.is_dir() {
        if !raw.is_some_and(|r| r.ends_with('/')) { return send(s, "302 Found", &format!("Location: {}/\r\n", encode(&v).trim_end_matches('/')), "", only_head).await; }
        let Ok(list) = sh.root().list(&v) else { return send(s, "404 Not Found", "", &missing(), only_head).await };
        let mut rows = String::new();
        if v != "/" { rows.push_str("<tr><td><a href=\"../\">../</a><td><td>"); }
        for f in list {
            let (y, m, d, h, mi, _) = date(f.mtime);
            let bar = if f.dir { "/" } else { "" };
            rows.push_str(&format!("<tr><td><a href=\"./{}{bar}\">{}{bar}</a><td>{}<td>{d:02}/{m:02}/{y} {h:02}:{mi:02} UTC", encode(&f.name), escape(&f.name), if f.dir { String::new() } else { human(f.size) }));
        }
        return send(s, "200 OK", "Cache-Control: no-store\r\n", &page(&escape(&v), &format!("<table><tr><th>Nome<th>Tamanho<th>Modificado{rows}</table>")), only_head).await;
    }
    let Ok(mut f) = tokio::fs::File::open(&p).await else { return send(s, "403 Forbidden", "", &page("Sem acesso", "<p>O arquivo não pôde ser aberto."), only_head).await };
    let size = f.metadata().await?.len();
    let (status, from, len) = match header("range").map(|r| range(r, size)) {
        None | Some(None) => ("200 OK", 0, size),
        Some(Some(Err(()))) => return send(s, "416 Range Not Satisfiable", &format!("Content-Range: bytes */{size}\r\n"), "", only_head).await,
        Some(Some(Ok((a, b)))) => ("206 Partial Content", a, b - a + 1),
    };
    let part = if status.starts_with("206") { format!("Content-Range: bytes {from}-{}/{size}\r\n", from + len - 1) } else { String::new() };
    s.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n{part}\r\n", mime(&v)).as_bytes()).await?;
    if only_head { return Ok(()); }
    f.seek(SeekFrom::Start(from)).await?;
    let r = copy(&mut f.take(len), s).await;
    sh.log.add(match &r { Ok(n) if *n == len => format!("{} baixou {v} ({})", a.ip(), human(*n)), _ => format!("{}: download de {v} interrompido", a.ip()) });
    r.map(|_| ())
}

/// `None` = formato que não atendemos (manda o arquivo todo); `Err` = fora do arquivo.
fn range(r: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let (a, b) = r.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = if a.is_empty() { (size.saturating_sub(b.parse().ok()?), size.checked_sub(1)) } else { (a.parse().ok()?, if b.is_empty() { size.checked_sub(1) } else { size.checked_sub(1).map(|z| z.min(b.parse().unwrap_or(z))) }) };
    Some(to.filter(|t| from <= *t).map(|t| (from, t)).ok_or(()))
}
fn decode(s: &str) -> Option<String> {
    let (b, mut v, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' { v.push(u8::from_str_radix(std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?, 16).ok()?); i += 3; } else { v.push(b[i]); i += 1; }
    }
    String::from_utf8(v).ok()
}
fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
fn escape(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
fn mime(v: &str) -> &'static str {
    match v.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).as_deref() {
        Some("txt" | "cfg" | "conf" | "log" | "rsc" | "ini" | "md" | "csv") => "text/plain; charset=utf-8",
        Some("html" | "htm") => "text/html; charset=utf-8", Some("css") => "text/css", Some("js") => "text/javascript", Some("json") => "application/json", Some("xml") => "application/xml",
        Some("png") => "image/png", Some("jpg" | "jpeg") => "image/jpeg", Some("gif") => "image/gif", Some("svg") => "image/svg+xml", Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partes_e_nomes() {
        assert_eq!(range("bytes=2-4", 10), Some(Ok((2, 4))));
        assert_eq!(range("bytes=8-", 10), Some(Ok((8, 9))));
        assert_eq!(range("bytes=-3", 10), Some(Ok((7, 9))));
        assert_eq!(range("bytes=5-99", 10), Some(Ok((5, 9))));
        assert_eq!(range("bytes=10-", 10), Some(Err(())));
        assert_eq!(range("bytes=0-", 0), Some(Err(())));
        assert_eq!(range("bytes=0-1,3-4", 10), Some(Ok((0, 9))));
        assert_eq!(decode("/a%20%C3%A7").as_deref(), Some("/a ç"));
        assert_eq!(decode("/%zz"), None);
        assert_eq!(encode("a ç#"), "a%20%C3%A7%23");
    }
}
