//! SSH com terminal e SFTP. Sem túneis e sem execução direta de comandos.
use super::{files::*, shell::{Keys, Shell}, Share};
use russh::{keys::{ssh_key::private::Ed25519Keypair, HashAlg, PrivateKey}, server::{start_stream, Auth, ChannelOpenHandle, Config, Handler, Msg, Session}, Channel, ChannelId, MethodKind, MethodSet, Pty};
use russh_sftp::protocol::{Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode};
use std::{collections::HashMap, io::{self, SeekFrom}, net::{IpAddr, SocketAddr}, sync::{atomic::{AtomicBool, Ordering}, Arc}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt}, net::TcpStream};

fn key(seed: &[u8; 32]) -> PrivateKey { PrivateKey::from(Ed25519Keypair::from_seed(seed)) }
pub fn fingerprint(seed: &[u8; 32]) -> String { key(seed).public_key().fingerprint(HashAlg::Sha256).to_string() }
pub fn config(seed: &[u8; 32]) -> Arc<Config> {
    let mut c = Config::default();
    c.methods = MethodSet::from(&[MethodKind::Password][..]);
    c.auth_rejection_time = Duration::from_secs(1);
    c.auth_rejection_time_initial = Some(Duration::ZERO);
    c.max_auth_attempts = 4;
    c.max_channels = 10;
    c.keys = vec![key(seed)];
    c.inactivity_timeout = None;
    c.keepalive_interval = Some(Duration::from_secs(30));
    c.nodelay = true;
    Arc::new(c)
}

pub(super) async fn client(c: Arc<Config>, s: TcpStream, a: SocketAddr, sh: Arc<Share>) {
    let inside = Arc::new(AtomicBool::new(false));
    let h = Ssh { sh, ip: a.ip(), inside: inside.clone(), open: HashMap::new(), size: HashMap::new(), keys: HashMap::new() };
    let slow = async { tokio::time::sleep(Duration::from_secs(60)).await; if inside.load(Ordering::Relaxed) { std::future::pending::<()>().await } };
    let run = async { if let Ok((_handle, f)) = start_stream(c, s, h).await { let _ = f.await; } };
    tokio::select! { _ = run => {} _ = slow => {} } // quem não entra em um minuto é desconectado
}

struct Ssh { sh: Arc<Share>, ip: IpAddr, inside: Arc<AtomicBool>, open: HashMap<ChannelId, Channel<Msg>>, size: HashMap<ChannelId, (u16, u16)>, keys: HashMap<ChannelId, Keys> }
impl Handler for Ssh {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        if !self.sh.login(user, password, self.ip) { return Ok(Auth::Reject { proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])), partial_success: false }); }
        self.inside.store(true, Ordering::Relaxed);
        self.sh.log.add(format!("{} entrou", self.ip));
        Ok(Auth::Accept)
    }
    async fn channel_open_session(&mut self, ch: Channel<Msg>, reply: ChannelOpenHandle, _: &mut Session) -> Result<(), Self::Error> {
        self.open.insert(ch.id(), ch);
        reply.accept().await;
        Ok(())
    }
    async fn channel_close(&mut self, id: ChannelId, _: &mut Session) -> Result<(), Self::Error> { self.open.remove(&id); self.size.remove(&id); self.keys.remove(&id); Ok(()) }
    #[allow(clippy::too_many_arguments)]
    async fn pty_request(&mut self, id: ChannelId, _: &str, c: u32, r: u32, _: u32, _: u32, _: &[(Pty, u32)], s: &mut Session) -> Result<(), Self::Error> {
        self.size.insert(id, (c.min(1000) as u16, r.min(1000) as u16));
        s.channel_success(id)
    }
    async fn window_change_request(&mut self, id: ChannelId, c: u32, r: u32, _: u32, _: u32, _: &mut Session) -> Result<(), Self::Error> {
        if let Some(k) = self.keys.get(&id) { k.size(c.min(1000) as u16, r.min(1000) as u16); }
        Ok(())
    }
    async fn exec_request(&mut self, id: ChannelId, _: &[u8], s: &mut Session) -> Result<(), Self::Error> { s.channel_failure(id) }
    async fn shell_request(&mut self, id: ChannelId, s: &mut Session) -> Result<(), Self::Error> {
        let Some(ch) = self.open.remove(&id) else { return s.channel_failure(id) };
        let mut t = match Shell::open(&self.sh.cfg.shell, self.size.get(&id).copied().unwrap_or((80, 24))) { Ok(t) => t, Err(m) => { self.sh.log.add(m); return s.channel_failure(id); } };
        self.keys.insert(id, t.keys.clone());
        s.channel_success(id)?;
        self.sh.log.add(format!("{} abriu o terminal", self.ip));
        let (h, sh, ip) = (s.handle(), self.sh.clone(), self.ip);
        tokio::spawn(async move {
            let (mut r, mut w) = tokio::io::split(ch.into_stream());
            let keys = t.keys.clone();
            let input = async { let mut b = [0u8; 4096]; while let Ok(n) = r.read(&mut b).await { if n == 0 { break; } keys.data(b[..n].to_vec()); } };
            let output = async { while let Some(d) = t.read().await { if w.write_all(&d).await.is_err() { break; } } let _ = w.flush().await; };
            tokio::select! { _ = input => {} _ = output => {} }
            let _ = h.exit_status_request(id, 0).await;
            let _ = h.eof(id).await;
            let _ = h.close(id).await;
            sh.log.add(format!("{ip} saiu do terminal"));
        });
        Ok(())
    }
    async fn subsystem_request(&mut self, id: ChannelId, name: &str, s: &mut Session) -> Result<(), Self::Error> {
        if name != "sftp" { return s.channel_failure(id); }
        let Some(ch) = self.open.remove(&id) else { return s.channel_failure(id) };
        s.channel_success(id)?;
        self.sh.log.add(format!("{} abriu o SFTP", self.ip));
        russh_sftp::server::run(ch.into_stream(), Sftp { sh: self.sh.clone(), ip: self.ip, open: HashMap::new(), next: 0 }).await;
        Ok(())
    }
}

enum Open { File { f: tokio::fs::File, name: String, append: bool, n: u64, wrote: bool }, Dir(Option<Vec<File>>) }
struct Sftp { sh: Arc<Share>, ip: IpAddr, open: HashMap<SftpHandle, Open>, next: u64 }
fn bad(x: io::Error) -> StatusCode {
    match x.kind() { io::ErrorKind::NotFound => StatusCode::NoSuchFile, io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied, _ => StatusCode::Failure }
}
fn done(id: u32) -> Result<Status, StatusCode> { Ok(Status { id, status_code: StatusCode::Ok, error_message: "Ok".into(), language_tag: "en-US".into() }) }
impl Sftp {
    fn path(&self, p: &SftpString) -> Result<String, StatusCode> { join("/", &p.to_string()).ok_or(StatusCode::PermissionDenied) }
    fn can_write(&self) -> Result<(), StatusCode> { if self.sh.cfg.write { Ok(()) } else { Err(StatusCode::PermissionDenied) } }
    fn handle(&mut self, id: u32, o: Open) -> Result<Handle, StatusCode> {
        if self.open.len() >= 100 { return Err(StatusCode::Failure); }
        self.next += 1;
        let handle = SftpHandle::from(self.next.to_string());
        self.open.insert(handle.clone(), o);
        Ok(Handle { id, handle })
    }
    fn attrs(&self, id: u32, p: &SftpString) -> Result<Attrs, StatusCode> { let m = self.sh.root().existing(&self.path(p)?).and_then(|p| p.metadata()).map_err(bad)?; Ok(Attrs { id, attrs: (&m).into() }) }
}
impl russh_sftp::server::Handler for Sftp {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode { StatusCode::OpUnsupported }
    async fn open(&mut self, id: u32, p: SftpString, fl: OpenFlags, _: FileAttributes) -> Result<Handle, StatusCode> {
        let name = self.path(&p)?;
        let write = fl.intersects(OpenFlags::WRITE | OpenFlags::APPEND | OpenFlags::CREATE | OpenFlags::TRUNCATE);
        let path = if write { self.can_write()?; self.sh.root().target(&name) } else { self.sh.root().existing(&name) }.map_err(bad)?;
        if path.is_dir() { return Err(StatusCode::Failure); }
        // no modo de acréscimo a posição é controlada aqui, em write()
        let mut o = tokio::fs::OpenOptions::new();
        o.read(fl.contains(OpenFlags::READ) || !write).write(write).truncate(fl.contains(OpenFlags::TRUNCATE));
        if fl.contains(OpenFlags::CREATE) { if fl.contains(OpenFlags::EXCLUDE) { o.create_new(true); } else { o.create(true); } }
        let f = o.open(path).await.map_err(bad)?;
        self.handle(id, Open::File { f, name, append: fl.contains(OpenFlags::APPEND), n: 0, wrote: false })
    }
    async fn close(&mut self, id: u32, h: SftpHandle) -> Result<Status, StatusCode> {
        if let Open::File { mut f, name, n, wrote, .. } = self.open.remove(&h).ok_or(StatusCode::Failure)? {
            f.flush().await.map_err(bad)?;
            drop(f.into_std().await);
            if wrote { self.sh.log.add(format!("{} enviou {name} ({})", self.ip, human(n))); } else if n > 0 { self.sh.log.add(format!("{} leu {name} ({})", self.ip, human(n))); }
        }
        done(id)
    }
    async fn read(&mut self, id: u32, h: SftpHandle, offset: u64, len: u32) -> Result<Data, StatusCode> {
        let Some(Open::File { f, n, .. }) = self.open.get_mut(&h) else { return Err(StatusCode::Failure) };
        f.seek(SeekFrom::Start(offset)).await.map_err(bad)?;
        let mut data = vec![];
        f.take(len.min(255 * 1024) as u64).read_to_end(&mut data).await.map_err(bad)?;
        if data.is_empty() && len > 0 { return Err(StatusCode::Eof); }
        *n += data.len() as u64;
        Ok(Data { id, data })
    }
    async fn write(&mut self, id: u32, h: SftpHandle, offset: u64, data: Vec<u8>) -> Result<Status, StatusCode> {
        self.can_write()?;
        let Some(Open::File { f, n, wrote, append, .. }) = self.open.get_mut(&h) else { return Err(StatusCode::Failure) };
        f.seek(if *append { SeekFrom::End(0) } else { SeekFrom::Start(offset) }).await.map_err(bad)?;
        f.write_all(&data).await.map_err(bad)?;
        f.flush().await.map_err(bad)?;
        *n += data.len() as u64;
        *wrote = true;
        done(id)
    }
    async fn lstat(&mut self, id: u32, p: SftpString) -> Result<Attrs, StatusCode> { self.attrs(id, &p) }
    async fn stat(&mut self, id: u32, p: SftpString) -> Result<Attrs, StatusCode> { self.attrs(id, &p) }
    async fn fstat(&mut self, id: u32, h: SftpHandle) -> Result<Attrs, StatusCode> {
        let Some(Open::File { f, .. }) = self.open.get(&h) else { return Err(StatusCode::Failure) };
        Ok(Attrs { id, attrs: (&f.metadata().await.map_err(bad)?).into() })
    }
    // data e permissão não são aplicadas; recusar faria alguns clientes tratarem o envio como falho
    async fn setstat(&mut self, id: u32, _: SftpString, _: FileAttributes) -> Result<Status, StatusCode> { self.can_write()?; done(id) }
    async fn fsetstat(&mut self, id: u32, _: SftpHandle, _: FileAttributes) -> Result<Status, StatusCode> { self.can_write()?; done(id) }
    async fn opendir(&mut self, id: u32, p: SftpString) -> Result<Handle, StatusCode> {
        let l = self.sh.root().list(&self.path(&p)?).map_err(bad)?.into_iter().map(|e| {
            let mut a = FileAttributes { size: Some(e.size), permissions: Some(if e.dir { 0o755 } else { 0o644 }), atime: Some(e.mtime as u32), mtime: Some(e.mtime as u32), ..Default::default() };
            if e.dir { a.set_dir(true) } else { a.set_regular(true) }
            File::new(e.name, a)
        }).collect();
        self.handle(id, Open::Dir(Some(l)))
    }
    async fn readdir(&mut self, id: u32, h: SftpHandle) -> Result<Name, StatusCode> {
        let Some(Open::Dir(l)) = self.open.get_mut(&h) else { return Err(StatusCode::Failure) };
        let mut all = l.take().filter(|l| !l.is_empty()).ok_or(StatusCode::Eof)?;
        let rest = all.split_off(all.len().min(100)); // em partes, para caber no pacote
        *l = Some(rest);
        Ok(Name { id, files: all })
    }
    async fn realpath(&mut self, id: u32, p: SftpString) -> Result<Name, StatusCode> { Ok(Name { id, files: vec![File::dummy(self.path(&p)?)] }) }
    async fn remove(&mut self, id: u32, p: SftpString) -> Result<Status, StatusCode> {
        self.can_write()?;
        let v = self.path(&p)?;
        self.sh.root().target(&v).and_then(std::fs::remove_file).map_err(bad)?;
        self.sh.log.add(format!("{} apagou {v}", self.ip));
        done(id)
    }
    async fn rmdir(&mut self, id: u32, p: SftpString) -> Result<Status, StatusCode> {
        self.can_write()?;
        let v = self.path(&p)?;
        self.sh.root().target(&v).and_then(std::fs::remove_dir).map_err(bad)?;
        self.sh.log.add(format!("{} apagou a pasta {v}", self.ip));
        done(id)
    }
    async fn mkdir(&mut self, id: u32, p: SftpString, _: FileAttributes) -> Result<Status, StatusCode> { self.can_write()?; self.sh.root().target(&self.path(&p)?).and_then(std::fs::create_dir).map_err(bad)?; done(id) }
    async fn rename(&mut self, id: u32, a: SftpString, b: SftpString) -> Result<Status, StatusCode> {
        self.can_write()?;
        let (va, vb) = (self.path(&a)?, self.path(&b)?);
        let (a, b) = (self.sh.root().target(&va).map_err(bad)?, self.sh.root().target(&vb).map_err(bad)?);
        if b.exists() { return Err(StatusCode::Failure); }
        std::fs::rename(a, b).map_err(bad)?;
        self.sh.log.add(format!("{} renomeou {va} para {vb}", self.ip));
        done(id)
    }
}
