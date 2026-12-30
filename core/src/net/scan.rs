//! Procura equipamentos na rede: ping, tabela ARP, portas TCP, nome no DNS e o anúncio dos MikroTik (MNDP).
use super::{icmp::{probe, Reply}, ident, tools::reverse};
use crate::{e, Res};
use serde::Serialize;
use std::{collections::{BTreeSet, HashSet}, net::{IpAddr, Ipv4Addr}, sync::Arc, time::Duration};
use tokio::{net::{TcpStream, UdpSocket}, sync::Semaphore, task::{spawn_blocking, JoinSet}, time::{sleep, timeout, Instant}};

pub const MAX: usize = 4096;
const MAX_PORTS: usize = 32;
const MNDP: u16 = 5678;

/// O que se sabe de um equipamento. Chega em partes: campo vazio quer dizer “sem novidade”.
#[derive(Clone, Default, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub ip: Option<Ipv4Addr>, pub mac: Option<String>, pub name: Option<String>, pub ms: Option<f64>, pub ports: Option<Vec<u16>>,
    /// Do anúncio MikroTik.
    pub identity: Option<String>, pub board: Option<String>, pub version: Option<String>, pub interface: Option<String>,
    /// O que o equipamento disse de si: página, Telnet, SSH ou SNMP.
    pub about: Option<String>,
    pub own: bool, pub gateway: bool,
    /// Está na rede, mas não responde ping.
    pub silent: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Msg { Host(Found), Progress { done: usize, total: usize }, Notice { text: String }, End }
pub type Out = Arc<dyn Fn(Msg) + Send + Sync>;

/// “10.0.0.0/24”, “10.0.0.1-50”, “10.0.0.1-10.0.1.20”, um IP só, ou vários separados por vírgula.
pub fn range(s: &str) -> Res<Vec<Ipv4Addr>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let ip = |t: &str| t.parse::<Ipv4Addr>().map_err(|_| format!("“{t}” não é um IP. Use 10.0.0.0/24 ou 10.0.0.1-50."));
    let mut v = BTreeSet::new();
    for p in s.split([',', ';']).filter(|p| !p.is_empty()) {
        let (a, b) = if let Some((n, l)) = p.split_once('/') {
            let l: u32 = l.parse().ok().filter(|l| *l <= 32).ok_or("a máscara vai de /0 a /32")?;
            let mask = u32::MAX.checked_shl(32 - l).unwrap_or(0);
            let (first, last) = (u32::from(ip(n)?) & mask, u32::from(ip(n)?) | !mask);
            if l >= 31 { (first, last) } else { (first + 1, last - 1) }
        } else if let Some((a, b)) = p.split_once('-') {
            let a = ip(a)?;
            let b = match b.parse::<u8>() { Ok(n) => { let o = a.octets(); Ipv4Addr::new(o[0], o[1], o[2], n) } Err(_) => ip(b)? };
            (a.into(), b.into())
        } else { let a = ip(p)?.into(); (a, a) };
        if b < a { return Err("o fim do intervalo vem antes do começo".into()); }
        if (b - a) as usize >= MAX { return Err(format!("o limite é de {MAX} endereços por vez (uma rede /20)")); }
        if a >> 24 == 0 || b >> 24 >= 224 { return Err("esse intervalo não é de equipamentos".into()); }
        v.extend((a..=b).map(Ipv4Addr::from));
    }
    if v.is_empty() { return Err("digite a rede. Ex.: 10.0.0.0/24".into()); }
    if v.len() > MAX { return Err(format!("o limite é de {MAX} endereços por vez (uma rede /20)")); }
    Ok(v.into_iter().collect())
}

#[derive(Clone, Debug, Serialize)]
pub struct Net { pub cidr: String, pub name: String, #[serde(skip)] ip: Ipv4Addr, #[serde(skip)] mask: u32 }
impl Net { fn has(&self, ip: Ipv4Addr) -> bool { u32::from(ip) & self.mask == u32::from(self.ip) & self.mask } }
/// Redes ligadas a este computador. Rede enorme vira a /24 em volta do IP daqui.
pub fn networks() -> Vec<Net> {
    let mut v: Vec<Net> = if_addrs::get_if_addrs().into_iter().flatten().filter_map(|i| {
        let if_addrs::IfAddr::V4(a) = &i.addr else { return None };
        let mask = u32::from(a.netmask);
        let len = mask.count_ones();
        if a.ip.is_loopback() || a.ip.is_link_local() || len > 30 { return None; }
        let show = if len < 20 { 24 } else { len };
        Some(Net { cidr: format!("{}/{show}", Ipv4Addr::from(u32::from(a.ip) & (u32::MAX << (32 - show)))), name: i.name.clone(), ip: a.ip, mask })
    }).collect();
    let gw = gateway();
    v.sort_by_key(|n| (!gw.is_some_and(|g| n.has(g)), n.cidr.clone()));
    v
}

#[derive(Clone, Copy, PartialEq)]
enum Arp { Ok, Checking }
/// O que o Windows sabe do MAC desse IP: confirmado agora, ou ainda conferindo.
#[cfg(windows)]
#[allow(non_upper_case_globals)]
fn arp(ip: Ipv4Addr) -> Option<(Arp, String)> {
    use windows_sys::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::*};
    let mut t: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIpNetTable2(AF_INET, &mut t) != 0 || t.is_null() { return None; }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let r = rows.iter().filter(|r| r.Address.Ipv4.sin_addr.S_un.S_addr == u32::from_ne_bytes(ip.octets()) && r.PhysicalAddressLength == 6).find_map(|r| {
            let st = match r.State { NlnsReachable => Arp::Ok, NlnsStale | NlnsDelay | NlnsProbe => Arp::Checking, _ => return None };
            Some((st, mac(&r.PhysicalAddress[..6])?))
        });
        FreeMibTable(t.cast());
        r
    }
}
/// MAC da placa deste computador: não aparece na tabela ARP.
#[cfg(windows)]
fn own_mac(ip: Ipv4Addr) -> Option<String> {
    let (mut b, mut n) = ([0u32; 2], 6u32);
    let ip = u32::from_ne_bytes(ip.octets());
    if unsafe { windows_sys::Win32::NetworkManagement::IpHelper::SendARP(ip, 0, b.as_mut_ptr().cast(), &mut n) } != 0 || n != 6 { return None; }
    mac(&[b[0].to_ne_bytes(), b[1].to_ne_bytes()].concat()[..6])
}
#[cfg(not(windows))]
fn own_mac(_: Ipv4Addr) -> Option<String> { None }
#[cfg(not(windows))]
fn arp(_: Ipv4Addr) -> Option<(Arp, String)> { None }
#[cfg(windows)]
fn gateway() -> Option<Ipv4Addr> {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    let mut r: MIB_IPFORWARDROW = unsafe { std::mem::zeroed() };
    // só consulta a tabela de rotas; nada é enviado
    if unsafe { GetBestRoute(u32::from_ne_bytes([8, 8, 8, 8]), 0, &mut r) } != 0 { return None; }
    Some(Ipv4Addr::from(r.dwForwardNextHop.to_ne_bytes())).filter(|g| !g.is_unspecified())
}
#[cfg(not(windows))]
fn gateway() -> Option<Ipv4Addr> { None }
pub(super) fn mac(b: &[u8]) -> Option<String> { if b.len() != 6 || b.iter().all(|x| *x == 0) { return None; } Some(b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(":")) }

fn ping(ip: Ipv4Addr) -> Option<f64> {
    (0..2).find_map(|_| match probe(ip.into(), 128, Duration::from_millis(800), 32) { Reply::Echo { from, ms, .. } if from == IpAddr::V4(ip) => Some(ms), _ => None })
}
async fn open_ports(ip: Ipv4Addr, ports: Arc<Vec<u16>>, tcp: Arc<Semaphore>) -> Vec<u16> {
    let mut set = JoinSet::new();
    for p in ports.iter().copied() {
        let tcp = tcp.clone();
        set.spawn(async move { let _one = tcp.acquire_owned().await.ok()?; matches!(timeout(Duration::from_millis(900), TcpStream::connect((ip, p))).await, Ok(Ok(_))).then_some(p) });
    }
    let mut v: Vec<u16> = set.join_all().await.into_iter().flatten().collect();
    v.sort();
    v
}

struct Job { community: Option<String>, all: HashSet<Ipv4Addr>, ports: Arc<Vec<u16>>, tcp: Arc<Semaphore>, icmp: Semaphore, nets: Vec<Net>, gw: Option<Ipv4Addr>, out: Out }
impl Job {
    /// Mostra logo o que já sabe, e completa com nome e portas.
    async fn detail(&self, ip: Ipv4Addr, ms: Option<f64>, ports: Option<Vec<u16>>) {
        let own = self.nets.iter().any(|n| n.ip == ip);
        let base = Found { ip: Some(ip), own, gateway: self.gw == Some(ip), silent: ms.is_none(), ..Default::default() };
        let mac = spawn_blocking(move || if own { own_mac(ip) } else { arp(ip).map(|a| a.1) }).await.ok().flatten();
        let has_mac = mac.is_some();
        (self.out)(Msg::Host(Found { ms, mac, ports: ports.clone(), ..base.clone() }));
        let name = spawn_blocking(move || reverse(ip.into(), Duration::from_millis(2500)));
        let ports = match ports { Some(p) => p, None => open_ports(ip, self.ports.clone(), self.tcp.clone()).await };
        (self.out)(Msg::Host(Found { ports: Some(ports.clone()), name: name.await.ok().flatten(), ..base.clone() }));
        let snmp = async { ident::snmp(ip, 161, self.community.as_deref()?).await };
        // a primeira medida sai junto com centenas de outras: mede de novo com a rede mais calma
        let again = async { if ms.is_some() { spawn_blocking(move || ping(ip)).await.ok().flatten() } else { None } };
        let (words, nb, snmp, again, talk) = tokio::join!(ident::banners(ip, &ports), ident::netbios(ip), snmp, again, ident::talk(ip));
        let (nb_name, nb_mac) = nb.unwrap_or_default();
        let snmp = snmp.unwrap_or_default();
        let about = snmp.about.or(talk.about).or_else(|| (!words.is_empty()).then(|| words.join(" · ")));
        (self.out)(Msg::Host(Found { ms: ms.zip(again).map(|(a, b)| a.min(b)), mac: nb_mac.or(talk.mac).filter(|_| !has_mac), name: snmp.name.or(nb_name).or(talk.name), about, ..base }));
        // o roteador conhece o MAC de quem está atrás dele, até de quem não responde ping
        for (ip, mac) in snmp.arp.into_iter().filter(|a| self.all.contains(&a.0)) { (self.out)(Msg::Host(Found { ip: Some(ip), mac: Some(mac), silent: true, ..Default::default() })); }
    }
    /// Devolve o IP que ainda depende da resposta ARP.
    async fn one(&self, ip: Ipv4Addr) -> Option<Ipv4Addr> {
        let ms = { let _one = self.icmp.acquire().await; spawn_blocking(move || ping(ip)).await.ok().flatten() };
        if ms.is_some() { self.detail(ip, ms, None).await; return None; }
        if self.nets.iter().any(|n| n.has(ip)) {
            // na mesma rede, quem bloqueia ping ainda responde ARP
            match spawn_blocking(move || arp(ip)).await.ok().flatten() { Some((Arp::Ok, _)) => self.detail(ip, None, None).await, Some(_) => return Some(ip), None => {} }
        } else {
            let p = open_ports(ip, self.ports.clone(), self.tcp.clone()).await;
            if !p.is_empty() { self.detail(ip, None, Some(p)).await; }
        }
        None
    }
    async fn late(&self, ip: Ipv4Addr) {
        for _ in 0..8 {
            match spawn_blocking(move || arp(ip)).await.ok().flatten() { Some((Arp::Ok, _)) => return self.detail(ip, None, None).await, Some(_) => sleep(Duration::from_secs(1)).await, None => return }
        }
    }
}

/// Para quando o futuro é descartado. `ips` vem de `range`.
pub async fn scan(ips: Vec<Ipv4Addr>, ports: Vec<u16>, community: Option<String>, out: Out) {
    let community = community.map(|c| c.trim().to_string()).filter(|c| !c.is_empty() && c.len() <= 64);
    let nets = networks();
    let near = ips.iter().any(|i| nets.iter().any(|n| n.has(*i)));
    let here: Vec<Ipv4Addr> = nets.iter().filter(|n| ips.iter().any(|i| n.has(*i))).map(|n| n.ip).collect();
    let job = Arc::new(Job { community, all: ips.iter().copied().collect(), ports: Arc::new(ports), tcp: Arc::new(Semaphore::new(256)), icmp: Semaphore::new(96), nets, gw: gateway(), out: out.clone() });
    let sweep = async {
        let total = ips.len();
        let mut set = JoinSet::new();
        for ip in ips { let j = job.clone(); set.spawn(async move { j.one(ip).await }); }
        let (mut done, mut wait) = (0, JoinSet::new());
        while let Some(r) = set.join_next().await {
            done += 1;
            if let Ok(Some(ip)) = r { let j = job.clone(); wait.spawn(async move { j.late(ip).await }); }
            out(Msg::Progress { done, total });
        }
        wait.join_all().await;
    };
    // o anúncio não atravessa roteador: só vale na própria rede
    let listen = async { if near { if let Err(m) = mikrotik(&here, MNDP, Ipv4Addr::BROADCAST, Duration::from_secs(10), &out).await { out(Msg::Notice { text: m }); } } };
    tokio::join!(sweep, listen);
    out(Msg::End);
}
pub fn check_ports(mut p: Vec<u16>) -> Res<Vec<u16>> {
    p.sort();
    p.dedup();
    if p.is_empty() || p.len() > MAX_PORTS || p[0] == 0 { return Err(format!("escolha de 1 a {MAX_PORTS} portas, entre 1 e 65535")); }
    Ok(p)
}

fn socket(ip: Ipv4Addr, port: u16) -> Res<UdpSocket> {
    use socket2::{Domain, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, None).map_err(e)?;
    // o Winbox usa a mesma porta e pode estar aberto
    s.set_reuse_address(true).map_err(e)?;
    s.set_broadcast(true).map_err(e)?;
    s.set_nonblocking(true).map_err(e)?;
    s.bind(&std::net::SocketAddrV4::new(ip, port).into()).map_err(e)?;
    UdpSocket::from_std(s.into()).map_err(e)
}
/// Pede aos MikroTik da rede que se apresentem, e escuta. Funciona até com equipamento sem IP.
async fn mikrotik(here: &[Ipv4Addr], port: u16, to: Ipv4Addr, time: Duration, out: &Out) -> Res<()> {
    let mut set = JoinSet::new();
    let end = Instant::now() + time;
    for ip in here {
        let Ok(s) = socket(*ip, port) else { continue };
        let out = out.clone();
        set.spawn(async move {
            let mut seen = HashSet::new();
            let mut buf = [0u8; 1500];
            for round in 0.. {
                let now = Instant::now();
                if now >= end { break; }
                if round < 3 { let _ = s.send_to(&[0; 4], (to, port)).await; }
                let until = if round < 3 { end.min(now + Duration::from_secs(2)) } else { end };
                while let Ok(r) = tokio::time::timeout_at(until, s.recv_from(&mut buf)).await {
                    // no Windows, um envio recusado volta como erro na leitura
                    let Ok((n, from)) = r else { sleep(Duration::from_millis(20)).await; continue };
                    let Some(mut f) = mndp(&buf[..n]) else { continue };
                    if f.ip.is_none() { if let IpAddr::V4(a) = from.ip() { f.ip = Some(a).filter(|a| !a.is_unspecified()); } }
                    if seen.insert((f.mac.clone(), f.ip)) { out(Msg::Host(f)); }
                }
            }
        });
    }
    if set.is_empty() { return Err("não deu para escutar os MikroTik: a porta 5678 está em uso por outro programa".into()); }
    set.join_all().await;
    Ok(())
}
/// Pacote MNDP: 4 bytes de cabeçalho e campos tipo(2) tamanho(2) valor.
fn mndp(p: &[u8]) -> Option<Found> {
    let mut f = Found::default();
    let mut r = p.get(4..)?;
    while r.len() >= 4 {
        let (t, n) = (u16::from_be_bytes([r[0], r[1]]), u16::from_be_bytes([r[2], r[3]]) as usize);
        let v = r.get(4..4 + n)?;
        r = &r[4 + n..];
        let text = || Some(String::from_utf8_lossy(v).chars().filter(|c| !c.is_control()).take(120).collect::<String>()).filter(|s| !s.is_empty());
        match t { 1 => f.mac = mac(v), 5 => f.identity = text(), 7 => f.version = text(), 12 => f.board = text(), 16 => f.interface = text(),
            17 => f.ip = <[u8; 4]>::try_from(v).ok().map(Ipv4Addr::from).filter(|a| !a.is_unspecified()), _ => {} }
    }
    f.mac.is_some().then_some(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    #[test]
    fn intervalos() {
        let n = |s: &str| range(s).map(|v| (v.len(), v[0].to_string(), v[v.len() - 1].to_string()));
        assert_eq!(n("192.168.1.77/24").unwrap(), (254, "192.168.1.1".into(), "192.168.1.254".into()));
        assert_eq!(n("10.0.0.0/20").unwrap().0, 4094);
        assert_eq!(n("10.0.0.4/31").unwrap().0, 2);
        assert_eq!(n("10.0.0.4/32").unwrap().0, 1);
        assert_eq!(n("10.0.0.1 - 50").unwrap().0, 50);
        assert_eq!(n("10.0.0.250-10.0.1.5, 10.0.0.251").unwrap().0, 12);
        for x in ["", "10.0.0.0/19", "0.0.0.0/0", "10.0.0.9-3", "10.0.0/24", "casa", "10.0.0.0/33", "224.0.0.1", "255.255.255.255", "0.0.0.1", "10.0.0.0/20,10.1.0.0/20"] { assert!(range(x).is_err(), "{x}"); }
    }
    fn packet(ip: bool) -> Vec<u8> {
        let mut p = vec![0, 0, 0, 9];
        let mut add = |t: u16, v: &[u8]| { p.extend(t.to_be_bytes()); p.extend((v.len() as u16).to_be_bytes()); p.extend(v); };
        add(1, &[0x48, 0x8f, 0x5a, 1, 2, 3]);
        add(5, "Torre\x1b[31m Sul".as_bytes());
        add(7, b"7.15 (stable)");
        add(8, b"MikroTik");
        add(12, b"RB750Gr3");
        if ip { add(17, &[10, 0, 0, 1]); }
        p
    }
    #[test]
    fn anuncio_mikrotik() {
        let f = mndp(&packet(true)).unwrap();
        assert_eq!((f.mac.as_deref(), f.identity.as_deref(), f.board.as_deref(), f.ip), (Some("48:8F:5A:01:02:03"), Some("Torre[31m Sul"), Some("RB750Gr3"), Some(Ipv4Addr::new(10, 0, 0, 1))));
        // o próprio pedido, pacote cortado e lixo
        assert!(mndp(&[0; 4]).is_none() && mndp(&[]).is_none() && mndp(&packet(true)[..20]).is_none() && mndp(&[255; 90]).is_none());
    }
    type Log = Arc<Mutex<Vec<Msg>>>;
    fn log() -> (Log, Out) { let l: Log = Default::default(); let k = l.clone(); (l, Arc::new(move |m| k.lock().unwrap().push(m))) }
    #[tokio::test]
    async fn escuta_mikrotik() {
        let me = Ipv4Addr::LOCALHOST;
        let port = std::net::UdpSocket::bind((me, 0)).unwrap().local_addr().unwrap().port();
        let ((l, out), here) = (log(), [me]);
        let dev = async { let s = UdpSocket::bind((me, 0)).await.unwrap(); sleep(Duration::from_millis(200)).await; for _ in 0..2 { s.send_to(&packet(false), (me, port)).await.unwrap(); } };
        let (r, _) = tokio::join!(mikrotik(&here, port, me, Duration::from_millis(700), &out), dev);
        r.unwrap();
        let l = l.lock().unwrap();
        assert!(matches!(&l[..], [Msg::Host(f)] if f.board.as_deref() == Some("RB750Gr3") && f.ip == Some(me)), "{l:?}");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn varre_o_proprio_computador() {
        let s = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (open, closed) = (s.local_addr().unwrap().port(), { let c = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); c.local_addr().unwrap().port() });
        let (l, out) = log();
        scan(range("127.0.0.1-3").unwrap(), check_ports(vec![open, closed]).unwrap(), None, out).await;
        let l = l.lock().unwrap();
        assert!(matches!(l.last(), Some(Msg::End)) && l.iter().any(|m| matches!(m, Msg::Progress { done: 3, total: 3 })));
        assert!(l.iter().any(|m| matches!(m, Msg::Host(f) if f.ip == Some(Ipv4Addr::LOCALHOST) && f.ms.is_some())), "{l:?}");
        assert!(l.iter().any(|m| matches!(m, Msg::Host(f) if f.ip == Some(Ipv4Addr::LOCALHOST) && f.ports.as_deref() == Some(&[open]))), "{l:?}");
    }
    /// Precisa de rede: cargo test -p omniterm-core gateway_na_tabela -- --ignored
    #[test]
    #[ignore]
    fn gateway_na_tabela() {
        let g = gateway().expect("sem gateway");
        ping(g);
        let me = networks()[0].ip;
        assert!(own_mac(me).is_some_and(|m| m.len() == 17), "MAC deste computador");
        assert!(arp(g).is_some_and(|a| a.1.len() == 17) && networks().first().is_some_and(|n| n.has(g)));
    }
}
