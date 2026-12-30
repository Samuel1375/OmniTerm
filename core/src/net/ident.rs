//! Descobre o que é um equipamento sem entrar nele: apresentação do SSH e do Telnet, página web, nome NetBIOS e SNMP.
use super::scan::mac;
use std::{net::Ipv4Addr, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpStream, UdpSocket}, time::timeout};

const WAIT: Duration = Duration::from_millis(2500);

/// Texto vindo da rede: uma linha, sem controle e curto.
fn clean(s: &str) -> Option<String> {
    let s = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then(|| s.chars().take(160).collect())
}
/// Lê até a condição, o limite ou o tempo acabar; devolve o que veio.
async fn read(s: &mut TcpStream, max: usize, done: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let mut v = vec![];
    let _ = timeout(WAIT, async { let mut b = [0u8; 2048]; while v.len() < max && !done(&v) { match s.read(&mut b).await { Ok(n) if n > 0 => v.extend_from_slice(&b[..n]), _ => break } } }).await;
    v
}
async fn connect(ip: Ipv4Addr, port: u16) -> Option<TcpStream> { timeout(WAIT, TcpStream::connect((ip, port))).await.ok()?.ok() }

fn ssh_text(b: &[u8]) -> Option<String> {
    let t = String::from_utf8_lossy(b);
    let v = t.lines().find_map(|l| l.strip_prefix("SSH-2.0-").or(l.strip_prefix("SSH-1.99-")))?.trim();
    let known = [("ROSSSH", "MikroTik RouterOS"), ("Cisco", "Cisco"), ("HUAWEI", "Huawei"), ("Comware", "HPE/H3C Comware"), ("OpenSSH_for_Windows", "Windows"), ("OmniTerm", "OmniTerm (servidor SSH)")];
    match known.iter().find(|k| v.starts_with(k.0)) { Some(k) => Some(k.1.into()), None => clean(v).map(|v| format!("SSH {v}")) }
}
/// Tira a negociação do Telnet e as cores, e descarta a linha que pede o login.
fn telnet_text(b: &[u8]) -> Option<String> {
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], b.get(i + 1)) {
            (255, Some(251..=254)) => i += 3,
            (255, Some(250)) => { while i < b.len() && !(b[i] == 255 && b.get(i + 1) == Some(&240)) { i += 1; } i += 2; }
            (255, _) => i += 2,
            (27, Some(b'[')) => { i += 2; while i < b.len() && !b[i].is_ascii_alphabetic() { i += 1; } i += 1; }
            (c, _) => { out.push(c); i += 1; }
        }
    }
    let t = String::from_utf8_lossy(&out).into_owned();
    let keep: Vec<&str> = t.lines().map(str::trim).filter(|l| {
        let w = l.to_lowercase();
        let asks = ["login:", "username:", "user:", "password:", "senha:", "usuario:", "user name:", "login authentication", "user access verification"].iter().any(|k| w == *k);
        l.chars().any(char::is_alphanumeric) && !asks
    }).take(3).collect();
    let s = keep.join(" ");
    // “DM2500 login:” também conta o nome
    clean(s.strip_suffix("login:").unwrap_or(&s))
}
fn http_text(b: &[u8]) -> Option<String> {
    let t = String::from_utf8_lossy(b);
    let (head, body) = t.split_once("\r\n\r\n").unwrap_or((&t, ""));
    let server = head.lines().find_map(|l| l.split_once(':').filter(|h| h.0.eq_ignore_ascii_case("server")).map(|h| h.1.trim()));
    // to_ascii_lowercase mantém as posições dos bytes
    let low = body.to_ascii_lowercase();
    let title = low.find("<title").and_then(|a| { let a = a + low[a..].find('>')? + 1; Some(&body[a..a + low[a..].find("</title")?]) }).and_then(clean);
    let title = title.map(|t| t.replace("&amp;", "&").replace("&nbsp;", " ").replace("&#39;", "'").replace("&quot;", "\""));
    match (title, server.and_then(clean)) { (Some(t), Some(s)) => Some(format!("{t} ({s})")), (Some(t), None) => Some(t), (None, Some(s)) => Some(format!("Web {s}")), _ => None }
}
/// Uma frase por serviço aberto, da mais reveladora para a menos.
pub async fn banners(ip: Ipv4Addr, ports: &[u16]) -> Vec<String> {
    let has = |p: u16| ports.contains(&p);
    let web = [80, 8080].into_iter().find(|p| has(*p));
    let http = async {
        let mut s = connect(ip, web?).await?;
        s.write_all(format!("GET / HTTP/1.0\r\nHost: {ip}\r\nUser-Agent: OmniTerm\r\nConnection: close\r\n\r\n").as_bytes()).await.ok()?;
        http_text(&read(&mut s, 32 * 1024, |b| b.windows(8).any(|w| w.eq_ignore_ascii_case(b"</title>"))).await)
    };
    let telnet = async { if !has(23) { return None; } let mut s = connect(ip, 23).await?; telnet_text(&read(&mut s, 4096, |b| b.trim_ascii_end().ends_with(b":")).await) };
    let ssh = async { if !has(22) { return None; } let mut s = connect(ip, 22).await?; ssh_text(&read(&mut s, 1024, |b| b.windows(4).any(|w| w == b"SSH-") && b.ends_with(b"\n")).await) };
    let (a, b, c) = tokio::join!(http, telnet, ssh);
    let mut v: Vec<String> = [a, b, c].into_iter().flatten().collect();
    v.dedup();
    v
}

async fn ask(ip: Ipv4Addr, port: u16, data: &[u8], ok: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    s.connect((ip, port)).await.ok()?;
    let mut b = vec![0u8; 65535];
    for _ in 0..2 {
        s.send(data).await.ok()?;
        let r = timeout(Duration::from_millis(1200), async { loop { match s.recv(&mut b).await { Ok(n) if ok(&b[..n]) => return Some(n), Ok(_) => {} Err(_) => return None } } }).await;
        match r { Ok(Some(n)) => { b.truncate(n); return Some(b); } Ok(None) => return None, Err(_) => {} }
    }
    None
}

/// Nome e MAC de um Windows, até atrás de roteador (NetBIOS, UDP 137).
pub async fn netbios(ip: Ipv4Addr) -> Option<(Option<String>, Option<String>)> {
    let mut q = vec![0x4f, 0x54, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20, b'C', b'K'];
    q.extend([b'A'; 30]);
    q.extend([0, 0, 0x21, 0, 1]);
    netbios_reply(&ask(ip, 137, &q, |b| b.starts_with(&[0x4f, 0x54])).await?)
}
fn netbios_reply(b: &[u8]) -> Option<(Option<String>, Option<String>)> {
    let n = *b.get(56)? as usize;
    let names = b.get(57..57 + n * 18)?;
    let name = names.chunks(18).find(|c| c[15] == 0 && c[16] & 0x80 == 0).and_then(|c| clean(&String::from_utf8_lossy(&c[..15])));
    Some((name, b.get(57 + n * 18..63 + n * 18).and_then(mac)))
}

/// O que celular, TV, impressora e afins contam de si, sem login.
#[derive(Default, Debug, PartialEq)]
pub struct Talk { pub name: Option<String>, pub mac: Option<String>, pub about: Option<String> }

// ---- mDNS: nome do aparelho, e modelo de Chromecast, AirPlay e impressora
const PTR: u16 = 12; const TXT: u16 = 16;
fn mdns_query(ip: Ipv4Addr) -> Vec<u8> {
    let [a, b, c, d] = ip.octets();
    let asks = [format!("{d}.{c}.{b}.{a}.in-addr.arpa"), "_googlecast._tcp.local".into(), "_airplay._tcp.local".into(), "_ipp._tcp.local".into()];
    let mut q = vec![0x4f, 0x54, 0, 0, 0, asks.len() as u8, 0, 0, 0, 0, 0, 0];
    for a in asks { for l in a.split('.') { q.push(l.len() as u8); q.extend(l.bytes()); } q.extend([0, 0, PTR as u8, 0x80, 1]); }
    q
}
/// Nome em partes e a posição seguinte. Os saltos só valem para trás, então sempre termina.
fn labels(b: &[u8], mut at: usize) -> Option<(Vec<String>, usize)> {
    let (mut v, mut end, mut low) = (vec![], None, at);
    loop {
        let n = *b.get(at)? as usize;
        if n >= 192 { let to = (n & 63) << 8 | *b.get(at + 1)? as usize; end.get_or_insert(at + 2); if to >= low { return None; } (at, low) = (to, to); continue; }
        if n == 0 { return Some((v, end.unwrap_or(at + 1))); }
        if n > 63 || v.len() > 40 { return None; }
        v.push(String::from_utf8_lossy(b.get(at + 1..at + 1 + n)?).into_owned());
        at += 1 + n;
    }
}
fn mdns_reply(b: &[u8]) -> Option<Talk> {
    let n = |at: usize| Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]));
    if n(2)? & 0x8000 == 0 { return None; }
    let (mut at, mut t) = (12, Talk::default());
    for _ in 0..n(4)? { at = labels(b, at)?.1 + 4; }
    for _ in 0..n(6)? as u32 + n(8)? as u32 + n(10)? as u32 {
        let Some((owner, p)) = labels(b, at) else { break };
        let (Some(kind), Some(len)) = (n(p), n(p + 8)) else { break };
        let from = p + 10;
        let Some(data) = b.get(from..from + len as usize) else { break };
        at = from + len as usize;
        let of = |s: &str| owner.iter().any(|l| l.eq_ignore_ascii_case(s));
        if kind == PTR && of("in-addr") { t.name = labels(b, from).and_then(|l| clean(l.0.first()?)).or(t.name.take()); }
        if kind != TXT { continue; }
        let mut r = data;
        while let Some((l, rest)) = r.split_first() {
            let Some(kv) = rest.get(..*l as usize) else { break };
            r = &rest[*l as usize..];
            let kv = String::from_utf8_lossy(kv);
            let Some((k, v)) = kv.split_once('=') else { continue };
            match k.to_ascii_lowercase().as_str() {
                "md" if of("_googlecast") => t.about = clean(v),
                "fn" if of("_googlecast") => t.name = clean(v),
                "model" if of("_airplay") => t.about = t.about.take().or(clean(v)),
                "deviceid" if of("_airplay") => t.mac = text_mac(v),
                "ty" if of("_ipp") => t.about = clean(v),
                _ => {}
            }
        }
    }
    (t != Talk::default()).then_some(t)
}
fn text_mac(s: &str) -> Option<String> { let v: Option<Vec<u8>> = s.trim().split([':', '-']).map(|x| u8::from_str_radix(x, 16).ok().filter(|_| x.len() == 2)).collect(); mac(&v?) }

// ---- UPnP: fabricante e modelo de roteador doméstico, TV, câmera e videogame
fn location(b: &[u8], ip: Ipv4Addr) -> Option<(u16, String)> {
    let t = String::from_utf8_lossy(b);
    let url = t.lines().find_map(|l| l.split_once(':').filter(|h| h.0.trim().eq_ignore_ascii_case("location")).map(|h| h.1.trim().to_string()))?;
    let (host, path) = url.strip_prefix("http://")?.split_once('/')?;
    let (h, port) = host.split_once(':').unwrap_or((host, "80"));
    // só busca no próprio equipamento que respondeu
    (h == ip.to_string() && path.len() < 300 && path.bytes().all(|b| b.is_ascii_graphic())).then_some((port.parse().ok()?, format!("/{path}")))
}
fn upnp_text(b: &[u8]) -> Option<Talk> {
    let t = String::from_utf8_lossy(b);
    let tag = |k: &str| { let a = t.find(&format!("<{k}>"))? + k.len() + 2; clean(&t[a..a + t[a..].find("</")?].replace("&amp;", "&")) };
    let (maker, model, number) = (tag("manufacturer"), tag("modelName"), tag("modelNumber"));
    let mut v: Vec<String> = vec![];
    for x in [maker, model, number].into_iter().flatten() { if !v.iter().any(|o| o.to_lowercase().contains(&x.to_lowercase())) { v.push(x); } }
    let r = Talk { name: tag("friendlyName"), mac: None, about: clean(&v.join(" ")) };
    (r != Talk::default()).then_some(r)
}
async fn upnp(ip: Ipv4Addr) -> Option<Talk> {
    // a resposta pode sair de outra porta: o que vale é o IP
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    let mut b = vec![0u8; 4096];
    let q = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: upnp:rootdevice\r\n\r\n";
    let mut to = None;
    for _ in 0..2 {
        s.send_to(q, (ip, 1900)).await.ok()?;
        to = timeout(Duration::from_millis(1500), async { loop { match s.recv_from(&mut b).await { Ok((n, a)) if a.ip() == ip => if let Some(l) = location(&b[..n], ip) { return Some(l); }, Ok(_) => {} Err(_) => return None } } }).await.unwrap_or(None);
        if to.is_some() { break; }
    }
    let (port, path) = to?;
    let mut s = connect(ip, port).await?;
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: {ip}:{port}\r\nUser-Agent: OmniTerm\r\nConnection: close\r\n\r\n").as_bytes()).await.ok()?;
    upnp_text(&read(&mut s, 64 * 1024, |b| b.windows(7).any(|w| w == b"</root>")).await)
}
pub async fn talk(ip: Ipv4Addr) -> Talk {
    let q = mdns_query(ip);
    let (m, u) = tokio::join!(async { mdns_reply(&ask(ip, 5353, &q, |b| mdns_reply(b).is_some()).await?) }, upnp(ip));
    let (m, u) = (m.unwrap_or_default(), u.unwrap_or_default());
    Talk { name: m.name.or(u.name), mac: m.mac, about: u.about.or(m.about) }
}

// ---- SNMP v2c, só leitura
const SYS_DESCR: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 1, 0];
const SYS_NAME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 5, 0];
const ARP_MAC: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 22, 1, 2];
fn tlv(tag: u8, v: &[u8]) -> Vec<u8> {
    let mut o = vec![tag];
    match v.len() { n @ 0..=127 => o.push(n as u8), n @ 128..=255 => o.extend([0x81, n as u8]), n => o.extend([0x82, (n >> 8) as u8, n as u8]) }
    o.extend(v);
    o
}
fn int(n: u32) -> Vec<u8> { let b = [&[0][..], &n.to_be_bytes()].concat(); let mut i = 0; while i < 4 && b[i] == 0 && b[i + 1] < 128 { i += 1; } tlv(2, &b[i..]) }
fn oid(o: &[u32]) -> Vec<u8> {
    let mut v = vec![(o[0] * 40 + o[1]) as u8];
    for n in &o[2..] { let mut p = vec![(n & 127) as u8]; let mut n = n >> 7; while n > 0 { p.insert(0, (n & 127) as u8 | 128); n >>= 7; } v.extend(p); }
    tlv(6, &v)
}
/// `bulk`: quantas linhas da tabela por pacote; 0 pede os valores exatos.
fn request(community: &str, id: u32, bulk: u32, oids: &[&[u32]]) -> Vec<u8> {
    let vars: Vec<u8> = oids.iter().flat_map(|o| tlv(0x30, &[oid(o), vec![5, 0]].concat())).collect();
    let pdu = tlv(if bulk > 0 { 0xa5 } else { 0xa0 }, &[int(id), int(0), int(bulk), tlv(0x30, &vars)].concat());
    tlv(0x30, &[int(1), tlv(4, community.as_bytes()), pdu].concat())
}
/// Próximo campo: tipo, conteúdo e o que sobra.
fn field(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (t, l) = (*b.first()?, *b.get(1)? as usize);
    let (n, at) = if l < 128 { (l, 2) } else { let k = l & 127; if k == 0 || k > 3 { return None; } (b.get(2..2 + k)?.iter().fold(0, |a, x| a << 8 | *x as usize), 2 + k) };
    Some((t, b.get(at..at.checked_add(n)?)?, &b[at + n..]))
}
type Var = (Vec<u32>, u8, Vec<u8>);
fn reply(b: &[u8], id: u32) -> Option<Vec<Var>> {
    let (_, m, _) = field(b)?;
    let (_, _, m) = field(m)?;
    let (_, _, m) = field(m)?;
    let (t, p, _) = field(m)?;
    let (_, rid, p) = field(p)?;
    if t != 0xa2 || rid.iter().fold(0u32, |a, x| a << 8 | *x as u32) != id { return None; }
    let (_, _, p) = field(p)?;
    let (_, _, p) = field(p)?;
    let (_, mut l, _) = field(p)?;
    let mut out = vec![];
    while let Some((_, v, rest)) = field(l) {
        l = rest;
        let (_, o, v) = field(v)?;
        let (t, v, _) = field(v)?;
        let (mut name, mut n) = (vec![*o.first()? as u32 / 40, *o.first()? as u32 % 40], 0u32);
        for x in &o[1..] { n = n << 7 | (*x & 127) as u32; if x & 128 == 0 { name.push(n); n = 0; } }
        out.push((name, t, v.to_vec()));
    }
    Some(out)
}
#[derive(Default, Debug)]
pub struct Snmp { pub about: Option<String>, pub name: Option<String>, pub arp: Vec<(Ipv4Addr, String)> }
/// Descrição, nome e, se for roteador, a tabela ARP: é ela que traz o MAC das redes atrás dele.
pub async fn snmp(ip: Ipv4Addr, port: u16, community: &str) -> Option<Snmp> {
    let r = ask(ip, port, &request(community, 1, 0, &[SYS_DESCR, SYS_NAME]), |b| reply(b, 1).is_some()).await?;
    let text = |o: &[u32]| reply(&r, 1)?.into_iter().find(|v| v.0 == o && v.1 == 4).and_then(|v| clean(&String::from_utf8_lossy(&v.2)));
    let mut out = Snmp { about: text(SYS_DESCR), name: text(SYS_NAME), arp: vec![] };
    let mut at = ARP_MAC.to_vec();
    for id in 2..400 {
        let Some(b) = ask(ip, port, &request(community, id, 25, &[&at]), |b| reply(b, id).is_some()).await else { break };
        let vars = reply(&b, id).unwrap_or_default();
        let mut more = false;
        for (o, t, v) in vars {
            // fim da tabela, ou equipamento que repete a resposta
            if !o.starts_with(ARP_MAC) || o <= at { more = false; break; }
            if let (4, [.., a, b, c, d], Some(m)) = (t, &o[..], mac(&v)) { out.arp.push((Ipv4Addr::new(*a as u8, *b as u8, *c as u8, *d as u8), m)); }
            at = o;
            more = true;
        }
        if !more { break; }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apresentacoes() {
        assert_eq!(ssh_text(b"aviso\r\nSSH-2.0-ROSSSH\r\n").as_deref(), Some("MikroTik RouterOS"));
        assert_eq!(ssh_text(b"SSH-2.0-OpenSSH_9.6\r\n").as_deref(), Some("SSH OpenSSH_9.6"));
        assert_eq!(telnet_text(b"\xff\xfd\x18\xff\xfa\x18\x01\xff\xf0\r\n\x1b[2JDATACOM DmSwitch 3000\r\nSW1 login:").as_deref(), Some("DATACOM DmSwitch 3000 SW1"));
        assert_eq!(telnet_text(b"\r\nUser Access Verification\r\n\r\nPassword:"), None);
        assert_eq!(http_text(b"HTTP/1.0 200 OK\r\nServer: lighttpd\r\n\r\n<html><TITLE>\n OLT &amp; ONU </TITLE>").as_deref(), Some("OLT & ONU (lighttpd)"));
        assert_eq!(http_text(b"HTTP/1.0 200 OK\r\n\r\n<title>sem fim"), None);
        for n in 0..60 { let b = vec![255u8; n]; telnet_text(&b); netbios_reply(&b); reply(&b, 1); }
    }
    #[test]
    fn aparelhos_se_apresentam() {
        let ip = Ipv4Addr::new(192, 0, 2, 7);
        assert_eq!(location(b"HTTP/1.1 200 OK\r\nLocation: http://192.0.2.7:49152/desc.xml\r\n\r\n", ip), Some((49152, "/desc.xml".into())));
        assert_eq!(location(b"HTTP/1.1 200 OK\r\nLOCATION: http://192.0.2.8/desc.xml\r\n\r\n", ip), None);
        assert_eq!(upnp_text(b"<root><friendlyName>TV da sala</friendlyName><manufacturer>LG</manufacturer><modelName>LG TV</modelName><modelNumber>55X</modelNumber></root>"), Some(Talk { name: Some("TV da sala".into()), mac: None, about: Some("LG LG TV 55X".into()) }));
        // resposta mDNS: nome pelo IP, com salto, e os dados do AirPlay
        let q = mdns_query(ip);
        let mut b = q.clone();
        (b[2], b[7], b[11]) = (0x84, 1, 1);
        b.extend([0xc0, 12, 0, 12, 0, 1, 0, 0, 0, 9, 0, 14, 6]);
        b.extend(b"iPhone\x05local\0");
        b.extend(b"\x04Sala\x08_airplay\x04_tcp\x05local\0\0\x10\0\x01\0\0\0\x09");
        let txt = b"\x1adeviceid=02:00:5e:00:00:01\x10model=AppleTV6,2";
        b.extend((txt.len() as u16).to_be_bytes());
        b.extend(txt);
        assert_eq!(mdns_reply(&b), Some(Talk { name: Some("iPhone".into()), mac: Some("02:00:5E:00:00:01".into()), about: Some("AppleTV6,2".into()) }));
        assert_eq!(mdns_reply(&q), None);
        for n in 0..b.len() { mdns_reply(&b[..n]); }
        b[12..14].copy_from_slice(&[0xc0, 12]);
        assert_eq!(mdns_reply(&b), None);
    }
    #[test]
    fn resposta_netbios() {
        let mut b = vec![0u8; 56];
        b.push(2);
        b.extend(b"GRUPO          \x00\x80\x00CASA-PC        \x00\x04\x00");
        b.extend([0x10, 0x20, 0x30, 1, 2, 3, 0, 0]);
        assert_eq!(netbios_reply(&b), Some((Some("CASA-PC".into()), Some("10:20:30:01:02:03".into()))));
    }
    #[tokio::test]
    async fn snmp_descricao_e_arp() {
        let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = s.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut b = [0u8; 2000];
            let row = |o: &[u32], v: &[u8]| tlv(0x30, &[oid(o), tlv(4, v)].concat());
            loop {
                let (n, a) = s.recv_from(&mut b).await.unwrap();
                let (_, m, _) = field(&b[..n]).unwrap();
                let (_, _, m) = field(m).unwrap();
                let (_, c, m) = field(m).unwrap();
                if c != b"leitura" { continue; }
                let (t, p, _) = field(m).unwrap();
                let id = field(p).unwrap().1.iter().fold(0u32, |a, x| a << 8 | *x as u32);
                let arp = |last: u32| [ARP_MAC, &[1, 10, 0, 200, last]].concat();
                let vars = match (t, id) { (0xa0, _) => [row(SYS_DESCR, b"DmSwitch 2500\r\nv1"), row(SYS_NAME, b"DM-CASA")].concat(), (_, 2) => [row(&arp(1), &[2, 0, 0, 0, 0, 1]), row(&arp(2), &[])].concat(), (_, 3) => [row(&arp(3), &[2, 0, 0, 0, 0, 3]), row(&[1, 3, 6, 1, 2, 1, 4, 22, 1, 3, 1], b"x")].concat(), _ => panic!("passou do fim") };
                let r = tlv(0x30, &[int(1), tlv(4, c), tlv(0xa2, &[int(id), int(0), int(0), tlv(0x30, &vars)].concat())].concat());
                s.send_to(&r, a).await.unwrap();
            }
        });
        let r = snmp(Ipv4Addr::LOCALHOST, port, "leitura").await.unwrap();
        assert_eq!((r.about.as_deref(), r.name.as_deref()), (Some("DmSwitch 2500 v1"), Some("DM-CASA")));
        assert_eq!(r.arp, [(Ipv4Addr::new(10, 0, 200, 1), "02:00:00:00:00:01".to_string()), (Ipv4Addr::new(10, 0, 200, 3), "02:00:00:00:00:03".to_string())]);
        assert!(snmp(Ipv4Addr::LOCALHOST, port, "errada").await.is_none());
    }
}
