//! Acompanha vários endereços ao mesmo tempo: serve ao Monitor e à luz da lista de sessões.
use super::{icmp::{probe, Reply}, tools::resolve};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{net::TcpStream, sync::Semaphore, task::{spawn_blocking, JoinSet}, time::{interval, timeout, Instant, MissedTickBehavior}};

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum How { Ping, Tcp, /** Ping; se não responder, tenta a porta. */ Either }
#[derive(Clone, Deserialize)]
pub struct Target { pub address: String, pub port: Option<u16>, pub how: How }
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sample { pub up: bool, pub ms: Option<f64>, pub error: Option<String> }

async fn tcp(to: SocketAddr) -> Sample {
    let t = Instant::now();
    let r = timeout(Duration::from_millis(1500), TcpStream::connect(to)).await;
    let ms = Some(t.elapsed().as_secs_f64() * 1000.0);
    match r { Ok(Ok(_)) => Sample { up: true, ms, error: None }, Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Sample { up: false, ms: None, error: Some("porta fechada".into()) }, _ => Sample::default() }
}
async fn sample(t: Target) -> Sample {
    let a = t.address.clone();
    let ip = match spawn_blocking(move || resolve(&a, false, false)).await { Ok(Ok(i)) => i, Ok(Err(m)) => return Sample { error: Some(m), ..Default::default() }, Err(_) => return Sample::default() };
    if t.how != How::Tcp {
        let r = spawn_blocking(move || probe(ip, 128, Duration::from_millis(1000), 32)).await;
        if let Ok(Reply::Echo { ms, .. }) = r { return Sample { up: true, ms: Some(ms), error: None }; }
        if t.how == How::Ping { return Sample::default(); }
    }
    let Some(p) = t.port else { return Sample::default() };
    let s = tcp((ip, p).into()).await;
    // para a luz da lista, recusar a porta também prova que está ligado
    if t.how == How::Either { Sample { up: s.up || s.error.is_some(), ms: None, error: None } } else { s }
}
/// Uma rodada por intervalo, na ordem dos alvos. Para quando o futuro é descartado.
pub async fn watch(targets: Vec<Target>, every: Duration, out: impl Fn(Vec<Sample>)) {
    let mut tick = interval(every);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let gate = Arc::new(Semaphore::new(64));
    loop {
        tick.tick().await;
        let mut set = JoinSet::new();
        for (i, t) in targets.iter().cloned().enumerate() { let g = gate.clone(); set.spawn(async move { let _one = g.acquire_owned().await; (i, sample(t).await) }); }
        let mut v = vec![Sample::default(); targets.len()];
        while let Some(r) = set.join_next().await { if let Ok((i, s)) = r { v[i] = s; } }
        out(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "multi_thread")]
    async fn ordem_modos_e_repeticao() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open = l.local_addr().unwrap().port();
        let shut = { let c = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); c.local_addr().unwrap().port() };
        let t = |address: &str, port, how| Target { address: address.into(), port, how };
        let list = vec![t("127.0.0.1", None, How::Ping), t("127.0.0.1", Some(open), How::Tcp), t("nao-existe.invalid", None, How::Ping), t("127.0.0.1", Some(shut), How::Either)];
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let h = tokio::spawn(watch(list, Duration::from_millis(50), move |v| { let _ = tx.send(v); }));
        for _ in 0..2 {
            let v = timeout(Duration::from_secs(20), rx.recv()).await.unwrap().unwrap();
            assert!(v[0].up && v[0].ms.is_some() && v[1].up && v[3].up, "{v:?}");
            assert!(!v[2].up && v[2].error.is_some(), "{v:?}");
        }
        h.abort();
        let c = sample(t("127.0.0.1", Some(shut), How::Tcp)).await;
        assert!(!c.up);
    }
}
