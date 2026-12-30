//! Servidores que o próprio programa oferece: FTP, TFTP, HTTP, SSH/SFTP e Telnet.
//! Só funcionam enquanto ligados na janela "Servidores"; fechar o programa encerra tudo.
mod files;
mod ftp;
mod http;
mod shell;
mod sshd;
mod telnetd;
mod tftp;

use crate::{e, now, random_hex, vault, Res};
use files::Root;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, VecDeque}, future::Future, net::{IpAddr, Ipv4Addr, SocketAddr}, path::PathBuf, sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex}, time::{Duration, Instant}};
use tokio::{net::{TcpListener, TcpStream, UdpSocket}, task::{JoinHandle, JoinSet}};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind { Ftp, Tftp, Http, Ssh, Telnet }
pub const KINDS: [Kind; 5] = [Kind::Ftp, Kind::Tftp, Kind::Http, Kind::Ssh, Kind::Telnet];
impl Kind {
    fn id(self) -> &'static str { match self { Kind::Ftp => "ftp", Kind::Tftp => "tftp", Kind::Http => "http", Kind::Ssh => "ssh", Kind::Telnet => "telnet" } }
    fn port(self) -> u16 { match self { Kind::Ftp => 21, Kind::Tftp => 69, Kind::Http => 80, Kind::Ssh => 22, Kind::Telnet => 23 } }
    fn shell(self) -> bool { matches!(self, Kind::Ssh | Kind::Telnet) }
    fn secret(self) -> String { vault::key(&format!("servidor-{}", self.id()), "password") }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub port: u16,
    /// IPv4 deste computador; vazio escuta em todas as redes.
    pub listen: String,
    pub folder: String,
    pub user: String,
    /// Sem usuário e senha. Só FTP e HTTP aceitam.
    pub anonymous: bool,
    /// Aceita receber, trocar e apagar arquivos.
    pub write: bool,
    pub shell: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Line { pub at: i64, pub text: String }
#[derive(Default)]
pub struct Log { lines: Mutex<VecDeque<Line>>, clients: AtomicUsize }
impl Log {
    pub fn add(&self, text: impl Into<String>) {
        // nomes vêm da rede: sem caracteres de controle e com tamanho limitado
        let text = text.into().chars().map(|c| if c.is_control() { '?' } else { c }).take(300).collect();
        let mut l = self.lines.lock().unwrap_or_else(|p| p.into_inner());
        if l.len() >= 200 { l.pop_front(); }
        l.push_back(Line { at: now(), text });
    }
    fn all(&self) -> Vec<Line> { self.lines.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect() }
}
struct Client(Arc<Log>);
impl Client { fn new(l: &Arc<Log>) -> Self { l.clients.fetch_add(1, Ordering::Relaxed); Client(l.clone()) } }
impl Drop for Client { fn drop(&mut self) { self.0.clients.fetch_sub(1, Ordering::Relaxed); } }

const TRIES: u32 = 5;
const BLOCK: Duration = Duration::from_secs(300);

/// O que os clientes de um mesmo servidor compartilham.
struct Share { cfg: Config, password: String, root: Option<Root>, log: Arc<Log>, bad: Mutex<HashMap<IpAddr, (u32, Instant)>> }
impl Share {
    fn root(&self) -> &Root { self.root.as_ref().expect("servidor de arquivos sempre tem pasta") }
    /// Depois de 5 senhas erradas o IP espera 5 minutos.
    fn login(&self, user: &str, password: &str, ip: IpAddr) -> bool {
        let mut bad = self.bad.lock().unwrap_or_else(|p| p.into_inner());
        bad.retain(|_, b| b.1.elapsed() < BLOCK);
        if bad.get(&ip).is_some_and(|b| b.0 >= TRIES) { return false; }
        // compara resumos para o tempo não depender de quantas letras acertou
        let same = |a: &str, b: &str| Sha256::digest(a.as_bytes()) == Sha256::digest(b.as_bytes());
        if !self.password.is_empty() && same(user, &self.cfg.user) & same(password, &self.password) { bad.remove(&ip); return true; }
        let b = bad.entry(ip).or_insert((0, Instant::now()));
        *b = (b.0 + 1, Instant::now());
        self.log.add(if b.0 >= TRIES { format!("{ip}: senha errada {TRIES} vezes, bloqueado por 5 minutos") } else { format!("{ip}: usuário ou senha incorretos") });
        false
    }
}

const MAX_CLIENTS: usize = 100;
/// Aceita conexões até a tarefa ser cancelada; as conexões abertas caem junto.
async fn serve<F, Fut>(l: TcpListener, sh: Arc<Share>, f: F)
where F: Fn(TcpStream, SocketAddr, Arc<Share>) -> Fut, Fut: Future<Output = ()> + Send + 'static {
    let mut set = JoinSet::new();
    loop {
        tokio::select! {
            r = l.accept() => match r {
                Ok((s, a)) => {
                    if set.len() >= MAX_CLIENTS { continue; }
                    let _ = s.set_nodelay(true);
                    let (c, fut) = (Client::new(&sh.log), f(s, a, sh.clone()));
                    set.spawn(async move { let _c = c; fut.await });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            },
            Some(_) = set.join_next(), if !set.is_empty() => {}
        }
    }
}

fn bind_error(kind: Kind, port: u16, x: std::io::Error) -> String {
    match x.kind() {
        std::io::ErrorKind::AddrInUse => format!("a porta {port} já está em uso por outro programa; feche-o ou escolha outra porta"),
        std::io::ErrorKind::PermissionDenied => format!("o Windows não liberou a porta {port}; escolha outra (por exemplo {})", if kind == Kind::Http { 8080 } else { 2000 + kind.port() }),
        std::io::ErrorKind::AddrNotAvailable => "o endereço escolhido não existe mais neste computador; escolha outro em “Escutar em”".into(),
        _ => format!("não foi possível abrir a porta {port}: {x}"),
    }
}
/// Confere a configuração, abre a porta e devolve a tarefa e a porta usada.
pub async fn launch(kind: Kind, cfg: Config, password: String, seed: [u8; 32], log: Arc<Log>) -> Res<(JoinHandle<()>, u16)> {
    let ip: Ipv4Addr = if cfg.listen.is_empty() { Ipv4Addr::UNSPECIFIED } else { cfg.listen.parse().map_err(|_| "endereço de escuta inválido")? };
    if kind.shell() || (kind == Kind::Ftp || kind == Kind::Http) && !cfg.anonymous {
        if cfg.user.trim().is_empty() || password.is_empty() { return Err("defina o usuário e a senha antes de ligar".into()); }
        if password.chars().count() < 8 { return Err("a senha precisa de pelo menos 8 caracteres".into()); }
    }
    let root = if kind == Kind::Telnet { None } else { Some(Root::new(&cfg.folder)?) };
    let port = cfg.port;
    let sh = Arc::new(Share { cfg, password, root, log, bad: Default::default() });
    if kind == Kind::Tftp {
        let s = UdpSocket::bind((ip, port)).await.map_err(|x| bind_error(kind, port, x))?;
        let port = s.local_addr().map_err(e)?.port();
        return Ok((tokio::spawn(tftp::run(s, ip, sh)), port));
    }
    let l = TcpListener::bind((ip, port)).await.map_err(|x| bind_error(kind, port, x))?;
    let port = l.local_addr().map_err(e)?.port();
    Ok((match kind {
        Kind::Ftp => tokio::spawn(serve(l, sh, ftp::client)),
        Kind::Http => tokio::spawn(serve(l, sh, http::client)),
        Kind::Telnet => tokio::spawn(serve(l, sh, telnetd::client)),
        _ => { let c = sshd::config(&seed); tokio::spawn(serve(l, sh, move |s, a, sh| sshd::client(c.clone(), s, a, sh))) }
    }, port))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status { kind: Kind, config: Config, has_password: bool, running: bool, clients: usize, fingerprint: Option<String>, log: Vec<Line> }

/// Configuração em `servidores.json`; senhas e chave do servidor SSH no cofre.
pub struct Servers { file: PathBuf, share: PathBuf, cfgs: Mutex<HashMap<Kind, Config>>, run: tokio::sync::Mutex<HashMap<Kind, JoinHandle<()>>>, logs: HashMap<Kind, Arc<Log>> }
impl Servers {
    /// `share` é a pasta que os servidores entregam, criada ao ligar.
    pub fn new(file: PathBuf, share: PathBuf) -> Self {
        let cfgs = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Servers { file, share, cfgs: Mutex::new(cfgs), run: Default::default(), logs: KINDS.iter().map(|k| (*k, Default::default())).collect() }
    }
    fn config(&self, k: Kind) -> Config {
        if let Some(c) = self.cfgs.lock().unwrap().get(&k) { return c.clone(); }
        let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "omniterm".into());
        Config { port: k.port(), listen: String::new(), folder: self.share.display().to_string(), user, anonymous: false, write: false, shell: "powershell".into() }
    }
    pub async fn state(&self) -> Res<Vec<Status>> {
        let run = self.run.lock().await;
        KINDS.iter().map(|&k| {
            let running = run.get(&k).is_some_and(|t| !t.is_finished());
            Ok(Status { kind: k, config: self.config(k), has_password: vault::get(&k.secret())?.is_some(), running, clients: self.logs[&k].clients.load(Ordering::Relaxed), log: self.logs[&k].all(),
                fingerprint: if k == Kind::Ssh { seed(false)?.map(|s| sshd::fingerprint(&s)) } else { None } })
        }).collect()
    }
    /// Senha ausente = manter a atual.
    pub async fn save(&self, k: Kind, c: Config, password: Option<String>) -> Res<()> {
        let run = self.run.lock().await;
        if run.get(&k).is_some_and(|t| !t.is_finished()) { return Err("pare o servidor antes de mudar a configuração".into()); }
        if c.port == 0 { return Err("a porta vai de 1 a 65535".into()); }
        if !["powershell", "cmd"].contains(&c.shell.as_str()) { return Err("terminal desconhecido".into()); }
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            if p.chars().any(char::is_control) || p.len() > 200 { return Err("a senha tem caractere que não dá para digitar".into()); }
            vault::set(&k.secret(), &p)?;
        }
        let mut all = self.cfgs.lock().unwrap();
        all.insert(k, c);
        std::fs::write(&self.file, serde_json::to_vec_pretty(&*all).map_err(e)?).map_err(|_| "não foi possível salvar a configuração".into())
    }
    pub async fn start(&self, k: Kind) -> Res<()> {
        let mut run = self.run.lock().await;
        if run.get(&k).is_some_and(|t| !t.is_finished()) { return Ok(()); }
        let c = self.config(k);
        if k != Kind::Telnet && c.folder == self.share.display().to_string() { std::fs::create_dir_all(&self.share).map_err(|x| format!("não foi possível criar a pasta: {x}"))?; }
        let seed = if k == Kind::Ssh { seed(true)?.unwrap_or_default() } else { [0; 32] };
        let log = self.logs[&k].clone();
        let (task, port) = launch(k, c, vault::get(&k.secret())?.unwrap_or_default(), seed, log.clone()).await?;
        log.add(format!("ligado na porta {port}"));
        run.insert(k, task);
        Ok(())
    }
    pub async fn stop(&self, k: Kind) {
        if let Some(t) = self.run.lock().await.remove(&k) {
            t.abort();
            let _ = t.await; // só volta com a porta já liberada
            self.logs[&k].add("desligado");
        }
    }
}
/// Semente da chave do servidor SSH: a mesma sempre, para os clientes reconhecerem este computador.
fn seed(create: bool) -> Res<Option<[u8; 32]>> {
    let key = vault::key("servidor-ssh", "chave");
    let hex = match vault::get(&key)? { Some(h) => h, None if create => { let h = random_hex(32); vault::set(&key, &h)?; h } None => return Ok(None) };
    let mut s = [0; 32];
    if hex.len() != 64 || !hex.is_ascii() { return Err("a chave do servidor SSH guardada no cofre está danificada".into()); }
    for (i, b) in s.iter_mut().enumerate() { *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| "a chave do servidor SSH guardada no cofre está danificada")?; }
    Ok(Some(s))
}
/// IPv4 deste computador, para o campo “Escutar em”.
pub fn addresses() -> Vec<(String, String)> {
    let mut v: Vec<_> = if_addrs::get_if_addrs().into_iter().flatten().filter(|i| i.ip().is_ipv4()).map(|i| (i.ip().to_string(), i.name)).collect();
    v.sort();
    v
}
