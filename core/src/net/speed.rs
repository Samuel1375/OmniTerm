//! Teste de velocidade entre dois pontos, com o protocolo do iperf3. Não usa servidor de terceiros.
use crate::{e, random_hex, Res};
use serde::Serialize;
use serde_json::{json, Value};
use std::{sync::{atomic::{AtomicU64, Ordering::Relaxed}, Arc}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream}, task::JoinSet, time::{interval, sleep, timeout, Instant}};

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Msg { Phase { name: &'static str }, Rate { bps: f64 }, Result { name: &'static str, bps: f64, bytes: u64 }, Log { text: String }, Error { text: String }, End }
pub type Out = Arc<dyn Fn(Msg) + Send + Sync>;

/// Conta os bytes quatro vezes por segundo até o tempo acabar. O começo fica fora da média: a conexão ainda está acelerando.
async fn meter(count: &AtomicU64, secs: u64, out: &Out) -> (f64, u64) {
    let (mut tick, start) = (interval(Duration::from_millis(250)), Instant::now());
    let skip = Duration::from_millis(if secs >= 5 { 1000 } else { 250 });
    let (mut last, mut base, mut n) = ((start, 0u64), None, 0);
    tick.tick().await;
    while start.elapsed() < Duration::from_secs(secs) {
        tick.tick().await;
        let now = Instant::now();
        n = count.load(Relaxed);
        out(Msg::Rate { bps: (n - last.1) as f64 * 8.0 / (now - last.0).as_secs_f64().max(0.001) });
        last = (now, n);
        if base.is_none() && start.elapsed() >= skip { base = Some((now, n)); }
    }
    let (t, b) = base.unwrap_or((start, 0));
    ((n - b) as f64 * 8.0 / (last.0 - t).as_secs_f64().max(0.001), n)
}

const START: u8 = 1; const RUNNING: u8 = 2; const TEST_END: u8 = 4; const PARAMS: u8 = 9; const CREATE: u8 = 10; const RESULTS: u8 = 13; const DISPLAY: u8 = 14; const DONE: u8 = 16;
const DENIED: u8 = 255; const FAILED: u8 = 254;
const BLOCK: usize = 128 * 1024;
async fn put_json(s: &mut TcpStream, v: &Value) -> Res<()> { let b = v.to_string(); s.write_u32(b.len() as u32).await.map_err(e)?; s.write_all(b.as_bytes()).await.map_err(e) }
async fn get_json(s: &mut TcpStream) -> Res<Value> {
    let n = s.read_u32().await.map_err(e)? as usize;
    if n > 256 * 1024 { return Err("resposta grande demais do outro lado".into()); }
    let mut b = vec![0; n];
    s.read_exact(&mut b).await.map_err(e)?;
    serde_json::from_slice(&b).map_err(e)
}
fn results(bytes: &[u64], secs: f64) -> Value {
    json!({ "cpu_util_total": 0.0, "cpu_util_user": 0.0, "cpu_util_system": 0.0, "sender_has_retransmits": 0, "streams": bytes.iter().enumerate().map(|(i, b)| json!({ "id": if i == 0 { 1 } else { i + 2 }, "bytes": b, "retransmits": -1, "jitter": 0, "errors": 0, "packets": 0, "start_time": 0, "end_time": secs })).collect::<Vec<_>>() })
}
fn total(v: &Value) -> u64 { v["streams"].as_array().into_iter().flatten().filter_map(|s| s["bytes"].as_u64()).sum() }
/// Cada conexão envia ou recebe até ser descartada, somando o que passou.
fn pump(set: &mut JoinSet<()>, mut s: TcpStream, send: bool, all: Arc<AtomicU64>, own: Arc<AtomicU64>) {
    set.spawn(async move {
        let mut b = vec![0u8; BLOCK];
        loop {
            let r = if send { s.write(&b).await } else { s.read(&mut b).await };
            match r { Ok(n) if n > 0 => { all.fetch_add(n as u64, Relaxed); own.fetch_add(n as u64, Relaxed); } _ => break }
        }
    });
}
async fn one(host: &str, port: u16, secs: u64, streams: usize, reverse: bool, out: &Out) -> Res<()> {
    let name = if reverse { "download" } else { "envio" };
    let open = || async { timeout(Duration::from_secs(5), TcpStream::connect((host, port))).await.ok().and_then(Result::ok).ok_or(format!("ninguém atendeu em {host}, porta {port}. O outro lado precisa estar escutando (iperf3 -s, ou o OmniTerm em “Esperar conexão”)")) };
    let cookie = format!("{}\0", &random_hex(18)).into_bytes();
    let mut c = open().await?;
    c.set_nodelay(true).ok();
    c.write_all(&cookie).await.map_err(e)?;
    let (all, mut own, mut set, mut rate) = (Arc::new(AtomicU64::new(0)), vec![], JoinSet::new(), (0.0, 0));
    loop {
        let st = timeout(Duration::from_secs(15), c.read_u8()).await.map_err(|_| "o outro lado parou de responder".to_string())?.map_err(|_| "o outro lado fechou a conexão".to_string())?;
        match st {
            PARAMS => put_json(&mut c, &{ let mut p = json!({ "tcp": true, "omit": 0, "time": secs, "num": 0, "blockcount": 0, "parallel": streams, "len": BLOCK, "pacing_timer": 1000, "client_version": "3.16" }); if reverse { p["reverse"] = true.into(); } p }).await?,
            CREATE => for _ in 0..streams { let mut s = open().await?; s.write_all(&cookie).await.map_err(e)?; let n = Arc::new(AtomicU64::new(0)); own.push(n.clone()); pump(&mut set, s, !reverse, all.clone(), n); },
            START => out(Msg::Phase { name }),
            RUNNING => { rate = meter(&all, secs, out).await; c.write_u8(TEST_END).await.map_err(e)?; }
            RESULTS => {
                let mine: Vec<u64> = own.iter().map(|n| n.load(Relaxed)).collect();
                put_json(&mut c, &results(&mine, secs as f64)).await?;
                let other = total(&get_json(&mut c).await?);
                // quem recebe sabe o que chegou; no envio, o contador daqui inclui o que ficou na fila
                if !reverse && other > 0 { rate = (rate.0.min(other as f64 * 8.0 / secs as f64 * 1.15), other); }
            }
            DISPLAY => { c.write_u8(DONE).await.map_err(e)?; out(Msg::Result { name, bps: rate.0, bytes: rate.1 }); return Ok(()); }
            DENIED => return Err("o outro lado está ocupado com outro teste".into()),
            FAILED => return Err("o outro lado recusou o teste".into()),
            _ => {}
        }
    }
}
/// Envia e depois recebe.
pub async fn client(host: String, port: u16, secs: u64, streams: usize, out: Out) {
    let r = async { one(&host, port, secs, streams, false, &out).await?; one(&host, port, secs, streams, true, &out).await };
    if let Err(text) = r.await { out(Msg::Error { text }); }
    out(Msg::End);
}
pub async fn listen(ip: std::net::Ipv4Addr, port: u16) -> Res<TcpListener> { TcpListener::bind((ip, port)).await.map_err(|_| format!("a porta {port} já está em uso por outro programa")) }
/// Atende um teste por vez, até ser descartado.
pub async fn server(l: TcpListener, out: Out) {
    loop {
        let Ok((c, from)) = l.accept().await else { sleep(Duration::from_millis(100)).await; continue };
        let ip = from.ip();
        out(Msg::Log { text: format!("{ip} conectou") });
        match serve(&l, c).await { Ok((send, bytes, secs)) => out(Msg::Log { text: format!("{ip} {} {:.0} Mbit/s", if send { "baixou a" } else { "enviou a" }, bytes as f64 * 8.0 / secs.max(0.1) / 1e6) }), Err(m) => out(Msg::Log { text: format!("{ip}: teste interrompido ({m})") }) }
    }
}
async fn serve(l: &TcpListener, mut c: TcpStream) -> Res<(bool, u64, f64)> {
    let quick = Duration::from_secs(10);
    c.set_nodelay(true).ok();
    let mut cookie = [0u8; 37];
    let late = |_| "sem resposta".to_string();
    timeout(quick, c.read_exact(&mut cookie)).await.map_err(late)?.map_err(e)?;
    c.write_u8(PARAMS).await.map_err(e)?;
    let p = timeout(quick, get_json(&mut c)).await.map_err(late)??;
    let (n, secs, send) = (p["parallel"].as_u64().unwrap_or(1).max(1), p["time"].as_u64().unwrap_or(10), p["reverse"].as_bool().unwrap_or(false));
    if p["udp"].as_bool().unwrap_or(false) || p["bidirectional"].as_i64().unwrap_or(0) != 0 || p["bidirectional"].as_bool().unwrap_or(false) || n > 64 || secs > 3600 {
        c.write_all(&[FAILED, 0, 0, 0, 14, 0, 0, 0, 0]).await.map_err(e)?;
        return Err("só atende teste TCP em um sentido por vez".into());
    }
    c.write_u8(CREATE).await.map_err(e)?;
    let (all, mut own, mut set, mut wait) = (Arc::new(AtomicU64::new(0)), vec![], JoinSet::new(), vec![]);
    while (wait.len() as u64) < n {
        let (mut s, _) = timeout(quick, l.accept()).await.map_err(late)?.map_err(e)?;
        let mut k = [0u8; 37];
        if timeout(quick, s.read_exact(&mut k)).await.map_err(late)?.is_err() { continue; }
        if k != cookie { let _ = s.write_u8(DENIED).await; continue; }
        wait.push(s);
    }
    c.write_all(&[START, RUNNING]).await.map_err(e)?;
    let start = Instant::now();
    for s in wait { let k = Arc::new(AtomicU64::new(0)); own.push(k.clone()); pump(&mut set, s, send, all.clone(), k); }
    let end = async { loop { tokio::select! { st = c.read_u8() => return st, r = l.accept() => if let Ok((mut s, _)) = r { let _ = s.write_u8(DENIED).await; } } } };
    if timeout(Duration::from_secs(secs + 15), end).await.map_err(late)?.map_err(e)? != TEST_END { return Err("cancelado pelo outro lado".into()); }
    let took = start.elapsed().as_secs_f64();
    // o que ainda estava no caminho
    if !send { sleep(Duration::from_millis(100)).await; }
    c.write_u8(RESULTS).await.map_err(e)?;
    timeout(quick, get_json(&mut c)).await.map_err(late)??;
    let bytes: Vec<u64> = own.iter().map(|n| n.load(Relaxed)).collect();
    put_json(&mut c, &results(&bytes, took)).await?;
    c.write_u8(DISPLAY).await.map_err(e)?;
    let _ = timeout(quick, c.read_u8()).await;
    Ok((send, bytes.iter().sum(), took))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    fn log() -> (Arc<Mutex<Vec<Msg>>>, Out) { let l: Arc<Mutex<Vec<Msg>>> = Default::default(); let k = l.clone(); (l, Arc::new(move |m| k.lock().unwrap().push(m))) }
    fn got(l: &[Msg], what: &str) -> bool { l.iter().any(|m| matches!(m, Msg::Result { name, bps, bytes } if *name == what && *bps > 1e6 && *bytes > 100_000)) }
    #[tokio::test(flavor = "multi_thread")]
    async fn entre_dois_pontos() {
        let l = listen("127.0.0.1".parse().unwrap(), 0).await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (sl, sout) = log();
        let h = tokio::spawn(server(l, sout));
        for _ in 0..2 {
            let (l, out) = log();
            timeout(Duration::from_secs(30), client("127.0.0.1".into(), port, 1, 3, out)).await.unwrap();
            let l = l.lock().unwrap();
            assert!(got(&l, "envio") && got(&l, "download") && l.last() == Some(&Msg::End), "{l:?}");
        }
        // quem tenta no meio de um teste é avisado, e pedido de UDP é recusado sem derrubar o servidor
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(&[b'a'; 37]).await.unwrap();
        assert_eq!(s.read_u8().await.unwrap(), PARAMS);
        put_json(&mut s, &json!({ "udp": true })).await.unwrap();
        assert_eq!(s.read_u8().await.unwrap(), FAILED);
        assert!(sl.lock().unwrap().iter().filter(|m| matches!(m, Msg::Log { text } if text.contains("Mbit/s"))).count() == 4);
        h.abort();
        let (l, out) = log();
        client("127.0.0.1".into(), { let c = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); c.local_addr().unwrap().port() }, 1, 1, out).await;
        assert!(matches!(&l.lock().unwrap()[..], [Msg::Error { .. }, Msg::End]));
    }
}
