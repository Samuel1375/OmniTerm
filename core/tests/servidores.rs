//! Cada servidor contra um cliente de verdade, só em 127.0.0.1 e em portas livres.
use omniterm_core::{db::Store, random_hex, servers::{launch, Config, Kind, Log}, session::*, ssh};
use std::{path::PathBuf, sync::{Arc, Mutex}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpStream, UdpSocket}, task::JoinHandle, time::timeout};

const PASS: &str = "senha-de-teste";
struct Srv { task: JoinHandle<()>, port: u16, dir: PathBuf }
impl Drop for Srv { fn drop(&mut self) { self.task.abort(); let _ = std::fs::remove_dir_all(&self.dir); } }
async fn up(kind: Kind, anonymous: bool, write: bool) -> Srv {
    let dir = std::env::temp_dir().join(format!("omniterm-servidor-{}", random_hex(4)));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("ola.txt"), "0123456789").unwrap();
    let c = Config { port: 0, listen: "127.0.0.1".into(), folder: dir.display().to_string(), user: "ana".into(), anonymous, write, shell: "cmd".into() };
    let (task, port) = launch(kind, c, PASS.into(), [7; 32], Arc::new(Log::default())).await.unwrap();
    Srv { task, port, dir }
}
/// Lê até aparecer o texto; responde a pergunta de cursor que o terminal do Windows faz ao abrir.
async fn until(s: &mut TcpStream, what: &str) -> String {
    let mut all = vec![];
    let r = timeout(Duration::from_secs(20), async { loop {
        let mut b = [0u8; 4096];
        let n = s.read(&mut b).await.unwrap();
        if n == 0 { return false; }
        if b[..n].windows(4).any(|w| w == b"\x1b[6n") { s.write_all(b"\x1b[1;1R").await.unwrap(); }
        all.extend_from_slice(&b[..n]);
        if String::from_utf8_lossy(&all).contains(what) { return true; }
    } }).await;
    let t = String::from_utf8_lossy(&all).into_owned();
    assert!(matches!(r, Ok(true)), "esperando “{what}”, veio: {t}");
    t
}

async fn get(port: u16, path: &str, extra: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n{extra}\r\n").as_bytes()).await.unwrap();
    let mut v = vec![];
    s.read_to_end(&mut v).await.unwrap();
    String::from_utf8_lossy(&v).into_owned()
}
#[tokio::test(flavor = "multi_thread")]
async fn http() {
    let s = up(Kind::Http, true, false).await;
    std::fs::write(s.dir.join("a & <b>.txt".replace(['<', '>'], "")), "x").unwrap();
    let l = get(s.port, "/", "").await;
    assert!(l.starts_with("HTTP/1.1 200") && l.contains("ola.txt") && l.contains("sub/") && l.contains("a &amp; b.txt"), "{l}");
    assert!(get(s.port, "/ola.txt", "").await.ends_with("\r\n\r\n0123456789"));
    let r = get(s.port, "/ola.txt", "Range: bytes=2-4\r\n").await;
    assert!(r.starts_with("HTTP/1.1 206") && r.ends_with("\r\n\r\n234"), "{r}");
    assert!(get(s.port, "/sub", "").await.contains("Location: /sub/\r\n"));
    for x in ["/../../Windows/win.ini", "/%2e%2e/%2e%2e/x", "/..%5c..%5cWindows%5cwin.ini"] { assert!(get(s.port, x, "").await.starts_with("HTTP/1.1 404"), "{x}"); }
    assert!(get(s.port, "/C:/Windows/win.ini", "").await.starts_with("HTTP/1.1 400"));

    let s = up(Kind::Http, false, false).await;
    assert!(get(s.port, "/", "").await.starts_with("HTTP/1.1 401"));
    assert!(get(s.port, "/", "Authorization: Basic YW5hOnNlbmhhLWRlLXRlc3Rl\r\n").await.starts_with("HTTP/1.1 200"));
    // depois de 5 erros o IP fica bloqueado mesmo com a senha certa
    for _ in 0..5 { assert!(get(s.port, "/", "Authorization: Basic YW5hOng=\r\n").await.starts_with("HTTP/1.1 401")); }
    assert!(get(s.port, "/", "Authorization: Basic YW5hOnNlbmhhLWRlLXRlc3Rl\r\n").await.starts_with("HTTP/1.1 401"));
}

struct F(TcpStream);
impl F {
    async fn new(port: u16) -> F { let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap(); until(&mut s, "220 ").await; F(s) }
    async fn cmd(&mut self, c: &str, want: &str) -> String { self.0.write_all(format!("{c}\r\n").as_bytes()).await.unwrap(); until(&mut self.0, want).await }
    async fn login(&mut self) { self.cmd("USER ana", "331").await; self.cmd(&format!("PASS {PASS}"), "230").await; self.cmd("TYPE I", "200").await; }
    async fn pasv(&mut self) -> TcpStream { let t = self.cmd("EPSV", "|)").await; let p = t.split('|').nth(3).unwrap().parse::<u16>().unwrap(); TcpStream::connect(("127.0.0.1", p)).await.unwrap() }
    async fn down(&mut self, c: &str) -> String { let mut d = self.pasv().await; self.0.write_all(format!("{c}\r\n").as_bytes()).await.unwrap(); let mut v = String::new(); d.read_to_string(&mut v).await.unwrap(); until(&mut self.0, "226").await; v }
    async fn up(&mut self, c: &str, data: &[u8]) { let mut d = self.pasv().await; self.0.write_all(format!("{c}\r\n").as_bytes()).await.unwrap(); d.write_all(data).await.unwrap(); d.shutdown().await.unwrap(); until(&mut self.0, "226").await; }
}
#[tokio::test(flavor = "multi_thread")]
async fn ftp() {
    let s = up(Kind::Ftp, false, true).await;
    let mut f = F::new(s.port).await;
    f.cmd("LIST", "530").await;
    f.cmd("USER ana", "331").await;
    f.cmd("PASS errada", "530").await;
    f.login().await;
    assert!(f.down("LIST -la").await.contains(" ola.txt\r\n"));
    assert_eq!(f.down("RETR ola.txt").await, "0123456789");
    f.cmd("REST 7", "350").await;
    assert_eq!(f.down("RETR ola.txt").await, "789");
    f.cmd("CWD sub", "250").await;
    f.up("STOR novo.cfg", b"abc").await;
    f.up("STOR novo.cfg", b"abcd").await;
    f.up("APPE novo.cfg", b"ef").await;
    assert_eq!(std::fs::read(s.dir.join("sub/novo.cfg")).unwrap(), b"abcdef");
    f.cmd("RNFR novo.cfg", "350").await;
    f.cmd("RNTO ../ola.txt", "553").await; // não sobrescreve
    f.cmd("RNFR novo.cfg", "350").await;
    f.cmd("RNTO ../velho.cfg", "250").await;
    f.cmd("DELE /velho.cfg", "250").await;
    f.cmd("RMD /", "550").await;
    f.cmd("RETR ../../../../Windows/win.ini", "550").await;
    // modo ativo: aceita o próprio cliente e recusa outro endereço
    f.cmd("PORT 10,1,2,3,200,10", "501").await;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let p = l.local_addr().unwrap().port();
    f.cmd(&format!("PORT 127,0,0,1,{},{}", p >> 8, p & 255), "200").await;
    f.0.write_all(b"RETR /ola.txt\r\n").await.unwrap();
    let mut v = String::new();
    l.accept().await.unwrap().0.read_to_string(&mut v).await.unwrap();
    assert_eq!(v, "0123456789");
    assert_eq!(std::fs::read_dir(s.dir.join("sub")).unwrap().count(), 0, "sobrou arquivo parcial");

    let s = up(Kind::Ftp, true, false).await;
    let mut f = F::new(s.port).await;
    f.cmd("USER anonymous", "331").await;
    f.cmd("PASS x", "230").await;
    f.cmd("STOR x", "550").await;
    f.cmd("DELE ola.txt", "550").await;
}

async fn tftp_get(port: u16, name: &str, opts: &[u8]) -> Result<Vec<u8>, String> {
    let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    s.send_to(&[&[0, 1][..], name.as_bytes(), b"\0octet\0", opts].concat(), ("127.0.0.1", port)).await.unwrap();
    let (mut b, mut out, mut size, mut next) = (vec![0u8; 9000], vec![], 512, 1u16);
    loop {
        let (n, a) = timeout(Duration::from_secs(5), s.recv_from(&mut b)).await.unwrap().unwrap();
        match b[1] {
            6 => { assert!(b[..n].windows(8).any(|w| w == b"blksize\0")); size = 1400; s.send_to(&[0, 4, 0, 0], a).await.unwrap(); }
            3 if b[2..4] == next.to_be_bytes() => { out.extend_from_slice(&b[4..n]); s.send_to(&[0, 4, b[2], b[3]], a).await.unwrap(); next = next.wrapping_add(1); if n - 4 < size { return Ok(out); } }
            5 => return Err(String::from_utf8_lossy(&b[4..n - 1]).into()),
            _ => {}
        }
    }
}
async fn tftp_put(port: u16, name: &str, data: &[u8]) -> Result<(), String> {
    let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    s.send_to(&[&[0, 2][..], name.as_bytes(), b"\0octet\0"].concat(), ("127.0.0.1", port)).await.unwrap();
    let mut b = [0u8; 600];
    for i in 0..=data.len() / 512 + 1 {
        let (n, a) = timeout(Duration::from_secs(5), s.recv_from(&mut b)).await.unwrap().unwrap();
        if b[1] == 5 { return Err(String::from_utf8_lossy(&b[4..n - 1]).into()); }
        assert_eq!(b[..4], [0, 4, (i >> 8) as u8, i as u8]);
        if i * 512 <= data.len() { s.send_to(&[&[0, 3, ((i + 1) >> 8) as u8, (i + 1) as u8][..], &data[i * 512..data.len().min(i * 512 + 512)]].concat(), a).await.unwrap(); }
    }
    Ok(())
}
#[tokio::test(flavor = "multi_thread")]
async fn tftp() {
    let s = up(Kind::Tftp, false, true).await;
    // mais de 65535 blocos: o número do bloco dá a volta
    let big: Vec<u8> = (0..512 * 65540 + 5usize).map(|i| (i * 31 >> 7) as u8).collect();
    std::fs::write(s.dir.join("firmware.bin"), &big).unwrap();
    assert!(tftp_get(s.port, "firmware.bin", b"").await.unwrap() == big);
    assert!(tftp_get(s.port, "/firmware.bin", b"blksize\x001400\0tsize\x000\0").await.unwrap() == big);
    assert!(tftp_get(s.port, "nada.bin", b"").await.is_err());
    assert!(tftp_get(s.port, "../../Windows/win.ini", b"").await.is_err());
    for n in [0, 5, 512, 1300] { tftp_put(s.port, "sub/config.txt", &big[..n]).await.unwrap(); assert_eq!(std::fs::read(s.dir.join("sub/config.txt")).unwrap(), big[..n]); }
    let s = up(Kind::Tftp, false, false).await;
    assert!(tftp_put(s.port, "x.txt", b"abc").await.is_err() && !s.dir.join("x.txt").exists());
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn telnet() {
    let s = up(Kind::Telnet, false, false).await;
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
    until(&mut c, "login: ").await;
    c.write_all(b"ana\r\0errada\r\0").await.unwrap();
    until(&mut c, "incorretos").await;
    c.write_all(format!("ana\r\n{PASS}\r\n").as_bytes()).await.unwrap();
    let t = until(&mut c, ">").await;
    assert!(!t.contains(PASS), "a senha não pode aparecer");
    c.write_all(b"set /a 40+2000 & whoami\r").await.unwrap();
    let me = std::env::var("USERNAME").unwrap().to_lowercase();
    // o Windows pode pôr o título da janela entre as duas respostas
    let t = until(&mut c, &format!("{}\\", std::env::var("COMPUTERNAME").unwrap().to_lowercase())).await;
    assert!(t.contains("2040"), "{t} {me}");
    c.write_all(b"exit\r").await.unwrap();
    let mut rest = vec![];
    timeout(Duration::from_secs(10), c.read_to_end(&mut rest)).await.expect("a conexão fecha com o terminal").ok();
}

/// O cliente SSH do próprio OmniTerm contra o servidor SSH: chave, senha errada, nome, terminal e fim.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn ssh_terminal() {
    let s = up(Kind::Ssh, false, false).await;
    let ctx = Ctx { store: Arc::new(Store::memory()), history_dir: std::env::temp_dir() };
    let all = Arc::new(Sessions::default());
    let (id, rx, done) = all.open();
    let log: Arc<Mutex<Vec<Event>>> = Default::default();
    let l = log.clone();
    tokio::spawn(ssh::run(ctx.clone(), Target { address: "127.0.0.1".into(), port: s.port, legacy: None, replace_equipment: false, cols: 100, rows: 30 }, rx, Arc::new(move |e| l.lock().unwrap().push(e)), done));
    let wait = |what: &'static str, f: fn(&[Event]) -> bool| { let log = log.clone(); async move { for _ in 0..300 { if f(&log.lock().unwrap()) { return; } tokio::time::sleep(Duration::from_millis(50)).await; } panic!("esperando {what}: {:?}", log.lock().unwrap()); } };
    fn text(v: &[Event]) -> String { v.iter().filter_map(|e| if let Event::Output(d) = e { Some(String::from_utf8_lossy(d).into_owned()) } else { None }).collect() }
    let login = |p: &str| Input::Answer(Answer::Login { login: Login { username: "ana".into(), password: Some(p.into()), host_name: Some("Meu PC".into()), ..Default::default() } });
    wait("chave", |v| v.iter().any(|e| matches!(e, Event::State(State::HostKey { .. })))).await;
    all.send(id, Input::Answer(Answer::HostKey { accept: true })).unwrap();
    wait("login", |v| v.iter().any(|e| matches!(e, Event::State(State::Login { reason: None, .. })))).await;
    all.send(id, login("errada")).unwrap();
    wait("recusa", |v| v.iter().any(|e| matches!(e, Event::State(State::Login { reason: Some(_), .. })))).await;
    all.send(id, login(PASS)).unwrap();
    wait("conectado", |v| v.iter().any(|e| matches!(e, Event::State(State::Connected { .. })))).await;
    assert_eq!(ctx.store.find_host("127.0.0.1", s.port, "ssh").unwrap().unwrap().name.as_deref(), Some("Meu PC"));
    wait("cursor", |v| text(v).contains("\x1b[6n") || text(v).contains('>')).await;
    all.send(id, Input::Data(b"\x1b[1;1R".to_vec())).unwrap();
    wait("prompt", |v| text(v).contains('>')).await;
    all.send(id, Input::Data(b"set /a 40+2000\r".to_vec())).unwrap();
    wait("conta", |v| text(v).contains("2040")).await;
    all.send(id, Input::Data(b"exit\r".to_vec())).unwrap();
    wait("fim", |v| v.iter().any(|e| matches!(e, Event::State(State::Exit { lost: false, .. })))).await;
}

struct Any;
impl russh::client::Handler for Any {
    type Error = russh::Error;
    async fn check_server_key(&mut self, _: &russh::keys::PublicKeyOrCertificate) -> Result<bool, russh::Error> { Ok(true) }
}
async fn sftp_of(port: u16) -> (russh::client::Handle<Any>, russh_sftp::client::SftpSession) {
    let mut h = russh::client::connect(Arc::new(Default::default()), ("127.0.0.1", port), Any).await.unwrap();
    assert!(!h.authenticate_password("ana", "errada").await.unwrap().success());
    assert!(h.authenticate_password("ana", PASS).await.unwrap().success());
    let c = h.channel_open_session().await.unwrap();
    c.request_subsystem(true, "sftp").await.unwrap();
    (h, russh_sftp::client::SftpSession::new(c.into_stream()).await.unwrap())
}
#[tokio::test(flavor = "multi_thread")]
async fn sftp() {
    let s = up(Kind::Ssh, false, true).await;
    let (h, f) = sftp_of(s.port).await;
    assert!(f.read_dir("/").await.unwrap().any(|e| e.file_name() == "ola.txt"));
    assert_eq!(f.read("/ola.txt").await.unwrap(), b"0123456789");
    let big: Vec<u8> = (0..700_001usize).map(|i| (i * 7 >> 3) as u8).collect();
    let mut w = f.create("/sub/novo.bin").await.unwrap();
    w.write_all(&big).await.unwrap();
    w.shutdown().await.unwrap();
    assert!(std::fs::read(s.dir.join("sub/novo.bin")).unwrap() == big && f.read("/sub/novo.bin").await.unwrap() == big);
    assert!(f.rename("/sub/novo.bin", "/ola.txt").await.is_err());
    f.rename("/sub/novo.bin", "/sub/b.bin").await.unwrap();
    f.remove_file("/sub/b.bin").await.unwrap();
    f.remove_dir("/sub").await.unwrap();
    assert!(f.read("/../../Windows/win.ini").await.is_err());
    // túnel não é oferecido
    assert!(h.channel_open_direct_tcpip("127.0.0.1", 80, "127.0.0.1", 1).await.is_err());

    let s = up(Kind::Ssh, false, false).await;
    let (_h, f) = sftp_of(s.port).await;
    assert!(f.create("/x").await.is_err() && f.remove_file("/ola.txt").await.is_err() && f.read("/ola.txt").await.is_ok());
}

#[tokio::test]
async fn nao_liga_sem_senha_e_libera_a_porta() {
    let c = |shell: &str| Config { port: 0, listen: "127.0.0.1".into(), folder: std::env::temp_dir().display().to_string(), user: "ana".into(), anonymous: true, write: false, shell: shell.into() };
    for k in [Kind::Ssh, Kind::Telnet] { for p in ["", "curta"] { assert!(launch(k, c("cmd"), p.into(), [7; 32], Default::default()).await.is_err()); } }
    let (t, port) = launch(Kind::Http, c("cmd"), "".into(), [7; 32], Default::default()).await.unwrap();
    assert!(launch(Kind::Http, Config { port, ..c("cmd") }, "".into(), [7; 32], Default::default()).await.unwrap_err().contains("já está em uso"));
    t.abort();
    let _ = t.await;
    launch(Kind::Http, Config { port, ..c("cmd") }, "".into(), [7; 32], Default::default()).await.unwrap().0.abort();
}

/// Equipamento Telnet de mentira: o nome escolhido no login vale mais que o do prompt.
#[tokio::test(flavor = "multi_thread")]
async fn nome_escolhido_no_login_telnet() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        for p in ["Username: ", "Password: "] { s.write_all(p.as_bytes()).await.unwrap(); let mut b = [0u8; 64]; let _ = s.read(&mut b).await; s.write_all(b"\r\n").await.unwrap(); }
        s.write_all(b"SW-ANTIGO#").await.unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let ctx = Ctx { store: Arc::new(Store::memory()), history_dir: std::env::temp_dir() };
    let all = Arc::new(Sessions::default());
    let (id, rx, done) = all.open();
    let log: Arc<Mutex<Vec<Event>>> = Default::default();
    let g = log.clone();
    tokio::spawn(omniterm_core::telnet::run(ctx.clone(), Target { address: "127.0.0.1".into(), port, legacy: None, replace_equipment: false, cols: 80, rows: 24 }, rx, Arc::new(move |e| g.lock().unwrap().push(e)), done));
    let mut sent = false;
    for _ in 0..200 {
        if !sent && log.lock().unwrap().iter().any(|e| matches!(e, Event::State(State::Login { .. }))) {
            sent = true;
            all.send(id, Input::Answer(Answer::Login { login: Login { username: "ana".into(), password: Some("x".into()), host_name: Some("Switch da sala".into()), ..Default::default() } })).unwrap();
        }
        let h = ctx.store.find_host("127.0.0.1", port, "telnet").unwrap();
        if h.is_some_and(|h| h.name.as_deref() == Some("Switch da sala") && h.detected_name.as_deref() == Some("SW-ANTIGO")) { return; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("nome não foi salvo: {:?} {:?}", ctx.store.find_host("127.0.0.1", port, "telnet"), log.lock().unwrap());
}

struct Router;
impl russh::server::Handler for Router {
    type Error = russh::Error;
    async fn auth_password(&mut self, _: &str, p: &str) -> Result<russh::server::Auth, russh::Error> { Ok(if p == PASS { russh::server::Auth::Accept } else { russh::server::Auth::reject() }) }
    async fn channel_open_session(&mut self, _: russh::Channel<russh::server::Msg>, reply: russh::server::ChannelOpenHandle, _: &mut russh::server::Session) -> Result<(), russh::Error> { reply.accept().await; Ok(()) }
    async fn exec_request(&mut self, id: russh::ChannelId, cmd: &[u8], s: &mut russh::server::Session) -> Result<(), russh::Error> {
        s.channel_success(id)?;
        s.data(id, format!("recebi {}\r\n", String::from_utf8_lossy(cmd)).into_bytes())?;
        s.eof(id)?;
        s.close(id)
    }
}
/// Consulta sem terminal: só entra com a chave conhecida e a senha certa.
/// O equipamento derruba quem demora a entrar (aqui, 1 s): quem digita com calma, ou erra e tenta de novo, precisa conseguir.
#[tokio::test(flavor = "multi_thread")]
async fn login_ssh_digitado_com_calma() {
    let s = up(Kind::Ssh, false, false).await;
    let (l, to) = (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), s.port);
    let port = l.local_addr().unwrap().port();
    let live = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let keep = live.clone();
    tokio::spawn(async move { loop {
        let (mut a, _) = l.accept().await.unwrap();
        let keep = keep.clone();
        tokio::spawn(async move {
            let mut b = TcpStream::connect(("127.0.0.1", to)).await.unwrap();
            let late = async { loop { tokio::time::sleep(Duration::from_secs(1)).await; if !keep.load(std::sync::atomic::Ordering::Relaxed) { return; } } };
            tokio::select! { _ = tokio::io::copy_bidirectional(&mut a, &mut b) => {} _ = late => {} }
        });
    } });
    let ctx = Ctx { store: Arc::new(Store::memory()), history_dir: std::env::temp_dir() };
    let sessions = Sessions::default();
    let (id, rx, done) = sessions.open();
    let (tx, mut ev) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(ssh::run(ctx.clone(), Target { address: "127.0.0.1".into(), port, legacy: None, replace_equipment: false, cols: 80, rows: 24 }, rx, Arc::new(move |e| { if let Event::State(s) = e { let _ = tx.send(s); } }), done));
    let send = |p: &str, save: bool| sessions.send(id, Input::Answer(Answer::Login { login: Login { username: "ana".into(), password: Some(p.into()), save_as: save.then(|| "sala".into()), ..Default::default() } })).unwrap();
    let mut asked = 0;
    loop {
        match timeout(Duration::from_secs(20), ev.recv()).await.unwrap().unwrap() {
            State::HostKey { .. } => sessions.send(id, Input::Answer(Answer::HostKey { accept: true })).unwrap(),
            State::Login { reason, .. } => {
                asked += 1;
                assert_eq!(reason.is_some(), asked == 2, "{reason:?}");
                tokio::time::sleep(Duration::from_millis(1500)).await;
                if asked == 1 { send("errada", true) } else { live.store(true, std::sync::atomic::Ordering::Relaxed); send(PASS, true) }
            }
            State::Connected { host_id } => { let c = ctx.store.host(host_id.unwrap()).unwrap().credential_id; assert_eq!(asked, 2); ctx.store.credential_delete(c.expect("o login fica salvo")).unwrap(); break; }
            State::Notice { text } => panic!("{text}"),
            State::Error { message, .. } | State::Exit { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    sessions.close_all();
}
#[tokio::test(flavor = "multi_thread")]
async fn consulta_por_ssh() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let key = russh::keys::PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[9; 32]));
    let fp = key.public_key().fingerprint(russh::keys::HashAlg::Sha256).to_string();
    let mut cfg = russh::server::Config::default();
    (cfg.keys, cfg.auth_rejection_time) = (vec![key], Duration::from_millis(50));
    let cfg = Arc::new(cfg);
    tokio::spawn(async move { loop { let (s, _) = l.accept().await.unwrap(); let cfg = cfg.clone(); tokio::spawn(async move { if let Ok(s) = russh::server::run_stream(cfg.clone(), s, Router).await { let _ = s.await; } }); } });
    let login = |p: &str| Resolved { user: "ana".into(), password: Some(p.into()), ..Default::default() };
    let ask = async |fp: &str, p: &str| ssh::command("127.0.0.1", port, false, fp, &login(p), "/ip arp print").await;
    assert_eq!(ask(&fp, PASS).await.unwrap(), "recebi /ip arp print\r\n");
    assert!(ask("SHA256:outra", PASS).await.unwrap_err().contains("chave"));
    assert!(ask(&fp, "senha-errada").await.unwrap_err().contains("senha"));
}