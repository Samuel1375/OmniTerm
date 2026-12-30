//! Pergunta ao roteador quem está nas redes atrás dele. O MAC não atravessa roteador: só ele tem essa tabela.
use crate::{session::Ctx, ssh, Res};
use serde::Serialize;
use std::{collections::{BTreeMap, HashSet}, net::Ipv4Addr};

/// `live`: está na tabela ARP. Só na lista do DHCP, pode ser um aparelho que já saiu.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Neighbor { pub ip: Ipv4Addr, pub mac: String, pub name: Option<String>, pub live: bool }

/// Todos só consultam. O próximo só é tentado se o anterior não trouxe nada.
const ASK: [&str; 5] = ["/ip arp print terse without-paging; /ip dhcp-server lease print terse without-paging", "show ip arp", "display arp", "show arp", "ip neigh"];

/// Aceita aa:bb:cc:dd:ee:ff, aa-bb-cc-dd-ee-ff, aabb.ccdd.eeff e aabb-ccdd-eeff.
fn mac(t: &str) -> Option<String> {
    let t = t.strip_prefix("mac-address=").unwrap_or(t);
    let p: Vec<&str> = t.split([':', '-', '.']).collect();
    if !matches!((p.len(), p[0].len()), (6, 2) | (3, 4)) || p.iter().any(|x| x.len() != p[0].len() || !x.bytes().all(|b| b.is_ascii_hexdigit())) { return None; }
    let h = p.concat().to_uppercase();
    if h == "000000000000" || h == "FFFFFFFFFFFF" { return None; }
    Some((0..6).map(|i| &h[i * 2..i * 2 + 2]).collect::<Vec<_>>().join(":"))
}
/// Valor de `chave=`, que no MikroTik pode ter espaços: vai até a próxima chave.
fn value(l: &str, key: &str) -> Option<String> {
    let v = &l[l.find(&format!(" {key}="))? + key.len() + 2..];
    let words: Vec<&str> = v.split(' ').enumerate().take_while(|(i, w)| *i == 0 || !w.contains('=')).map(|w| w.1).collect();
    let s: String = words.join(" ").trim().trim_matches('"').chars().filter(|c| !c.is_control()).take(100).collect();
    (!s.is_empty()).then_some(s)
}
pub fn parse(text: &str) -> Vec<Neighbor> {
    let mut all: BTreeMap<Ipv4Addr, Neighbor> = BTreeMap::new();
    for l in text.lines() {
        if ["status=failed", "status=incomplete", "FAILED", "INCOMPLETE"].iter().any(|k| l.contains(k)) { continue; }
        let mut w = l.split_whitespace();
        let ip = w.clone().find_map(|t| t.strip_prefix("address=").unwrap_or(t).parse::<Ipv4Addr>().ok());
        let (Some(ip), Some(mac)) = (ip, w.find_map(mac)) else { continue };
        let live = !l.contains(" server=");
        let name = value(l, "host-name").or_else(|| value(l, "comment"));
        match all.get_mut(&ip) {
            // a tabela ARP mostra quem usa o IP agora
            Some(o) => { if live && !o.live { o.mac = mac; } else if o.mac != mac { continue; } o.live |= live; o.name = o.name.take().or(name); }
            None => { all.insert(ip, Neighbor { ip, mac, name, live }); }
        }
    }
    all.into_values().collect()
}
/// Usa o login salvo neste host e só fala com um equipamento cuja chave já foi confirmada antes.
pub async fn router(ctx: &Ctx, host: i64, wanted: &HashSet<Ipv4Addr>) -> Res<Vec<Neighbor>> {
    let h = ctx.store.host(host)?;
    if h.protocol != "ssh" { return Err("a consulta ao roteador precisa ser por SSH".into()); }
    let key = ctx.store.known_host(&h.address, h.port)?.ok_or("abra esse roteador por SSH uma vez, para confirmar a chave dele, e tente de novo")?;
    let login = ctx.saved(h.credential_id.ok_or("esse roteador não tem login salvo")?)?;
    for cmd in ASK {
        let l = parse(&ssh::command(&h.address, h.port, h.legacy, &key.fingerprint, &login, cmd).await?);
        if !l.is_empty() { return Ok(l.into_iter().filter(|n| wanted.contains(&n.ip)).collect()); }
    }
    Err("entrei no equipamento, mas ele não mostrou a tabela de MACs. Confira se é o roteador dessas redes e se o login pode consultar".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(ip: &str, mac: &str, name: Option<&str>, live: bool) -> Neighbor { Neighbor { ip: ip.parse().unwrap(), mac: mac.into(), name: name.map(Into::into), live } }
    #[test]
    fn mikrotik_junta_arp_e_dhcp() {
        let t = " 0 DC address=192.0.2.10 mac-address=02:00:00:00:00:0a interface=bridge status=reachable \r\n 1 D address=192.0.2.11 interface=bridge status=failed\r\n\
                 0 D address=192.0.2.10 mac-address=02:00:00:00:00:0A client-id=1:2 address-lists= server=dhcp1 dhcp-option= status=bound host-name=Celular da sala last-seen=1m\r\n\
                 1   address=192.0.2.12 mac-address=02:00:00:00:00:0C server=dhcp1 status=waiting last-seen=never comment=\"TV\"\r\n";
        assert_eq!(parse(t), [n("192.0.2.10", "02:00:00:00:00:0A", Some("Celular da sala"), true), n("192.0.2.12", "02:00:00:00:00:0C", Some("TV"), false)]);
    }
    #[test]
    fn outros_fabricantes() {
        let c = "Protocol  Address          Age (min)  Hardware Addr   Type   Interface\nInternet  192.0.2.1   5   0200.0000.0001  ARPA   Vlan10\nInternet  192.0.2.2   0   Incomplete      ARPA\n";
        assert_eq!(parse(c), [n("192.0.2.1", "02:00:00:00:00:01", None, true)]);
        assert_eq!(parse("192.0.2.3   0200-0000-0003  18  D-0  GE0/0/1\n192.0.2.4 dev br0 lladdr 02:00:00:00:00:04 STALE\n192.0.2.5 dev br0 FAILED").len(), 2);
        assert!(parse("bad command name ip (line 1 column 2)\n% Invalid input é ção").is_empty());
    }
}
