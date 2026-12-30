#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use serde::{Deserialize, Serialize};
use omniterm_core::{assistant, backup, claude, db::*, e, history, import, local, net, now, serial, servers, session::*, ssh, telnet, update, Res};
use std::{collections::HashMap, fs, path::PathBuf, sync::{atomic::{AtomicBool, AtomicU32, Ordering}, Arc, Mutex}};
use tauri::{ipc::{Channel, InvokeResponseBody}, AppHandle, Emitter, Manager, LogicalPosition, LogicalSize, State, WebviewBuilder, WebviewUrl, WebviewWindowBuilder, Window};

struct App { ctx: Ctx, sessions: Sessions, owners: Mutex<Vec<(String, u64)>>, windows: AtomicU32, updating: AtomicBool, servers: servers::Servers, jobs: Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>> }
impl App {
    /// Um trabalho de cada tipo por janela: começar outro para o anterior.
    fn job(&self, w: &Window, kind: &str, f: impl std::future::Future<Output = ()> + Send + 'static) {
        let h = tauri::async_runtime::spawn(f);
        if let Some(o) = self.jobs.lock().unwrap().insert(format!("{} {kind}", w.label()), h) { o.abort(); }
    }
}
type S<'a> = State<'a, App>;
type Out = Channel<InvokeResponseBody>;

/// Texto vai em bytes; o resto em JSON.
fn sink(ch: Out) -> Sink {
    Arc::new(move |ev| { let _ = ch.send(match ev {
        Event::Output(d) => InvokeResponseBody::Raw(d),
        Event::State(s) => InvokeResponseBody::Json(serde_json::to_string(&s).unwrap_or_default()),
    }); })
}
/// Avisa as outras janelas que a lista mudou.
fn changed(a: &AppHandle) { let _ = a.emit("changed", ()); }

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Open { Ssh(Target), Telnet(Target), Serial(serial::Config), Local { shell: String, cols: u16, rows: u16 }, Net { command: Option<String>, cols: u16, rows: u16 } }

#[tauri::command(async)]
fn session_open(w: Window, s: S, open: Open, out: Out) -> Res<u64> {
    let (id, rx, done) = s.sessions.open();
    let sk = sink(out);
    s.owners.lock().unwrap().push((w.label().into(), id));
    match open {
        Open::Ssh(t) => { tauri::async_runtime::spawn(ssh::run(s.ctx.clone(), t, rx, sk, done)); }
        Open::Telnet(t) => { tauri::async_runtime::spawn(telnet::run(s.ctx.clone(), t, rx, sk, done)); }
        Open::Serial(c) => serial::start(c, rx, sk, done),
        Open::Local { shell, cols, rows } => local::start(&shell, cols, rows, rx, sk, done)?,
        Open::Net { command, cols, rows } => net::start(command, cols, rows, rx, sk, done),
    }
    Ok(id)
}
#[tauri::command(async)]
fn session_write(s: S, id: u64, data: String) -> Res<()> { s.sessions.send(id, Input::Data(data.into_bytes())) }
/// Texto enviado pelo programa (backup): não conta como digitação.
#[tauri::command(async)]
fn session_send(s: S, id: u64, data: String) -> Res<()> { s.sessions.send(id, Input::Text(data)) }
#[tauri::command(async)]
fn session_resize(s: S, id: u64, cols: u16, rows: u16) -> Res<()> { s.sessions.send(id, Input::Resize(cols.max(2), rows.max(2))) }
#[tauri::command(async)]
fn session_answer(s: S, id: u64, answer: Answer) -> Res<()> { s.sessions.send(id, Input::Answer(answer)) }
#[tauri::command(async)]
fn session_record(s: S, id: u64, on: bool) -> Res<()> { s.sessions.send(id, Input::Record(on)) }
/// Sinal Break da porta serial: entra no ROMMON e em recuperação de senha.
#[tauri::command(async)]
fn session_break(s: S, id: u64) -> Res<()> { s.sessions.send(id, Input::Break) }
#[tauri::command(async)]
fn serial_ports() -> Vec<serial::Port> { serial::ports() }
#[tauri::command(async)]
fn session_close(s: S, id: u64) -> Res<()> { s.owners.lock().unwrap().retain(|o| o.1 != id); s.sessions.send(id, Input::Close) }
/// Digita uma senha salva no terminal sem que ela passe pela tela.
#[tauri::command(async)]
fn session_send_secret(s: S, id: u64, credential_id: i64, field: String) -> Res<()> {
    let c = s.ctx.store.credential(credential_id)?;
    let v = match field.as_str() { "username" => Some(c.username.clone()), "password" | "enable" => s.ctx.store.secret(&c, &field)?, _ => None }.ok_or("esse login não tem essa senha salva")?;
    s.sessions.send(id, Input::Data(format!("{v}\r").into_bytes()))
}

#[tauri::command(async)]
fn tree(s: S) -> Res<Tree> { s.ctx.store.tree() }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostInput { id: Option<i64>, address: String, port: u16, protocol: String, name: Option<String>, folder_id: Option<i64>, credential_id: Option<i64>, legacy: bool }
#[tauri::command(async)]
fn host_save(a: AppHandle, s: S, host: HostInput) -> Res<i64> {
    let st = &s.ctx.store;
    let id = st.host_save(host.id, &host.address, host.port, &host.protocol, host.name.as_deref(), host.folder_id, host.credential_id)?;
    st.host_set(id, "legacy", host.legacy)?;
    changed(&a);
    Ok(id)
}
#[tauri::command(async)]
fn host_name(a: AppHandle, s: S, id: i64, name: String) -> Res<()> { s.ctx.store.host_set_name(id, Some(&name), None)?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn host_delete(a: AppHandle, s: S, id: i64) -> Res<()> { let f = s.ctx.store.host_delete(id)?; history::remove(&s.ctx.history_dir, &f); changed(&a); Ok(()) }
#[tauri::command(async)]
fn host_history(a: AppHandle, s: S, id: i64, on: bool) -> Res<()> { s.ctx.store.host_set(id, "history", on)?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn folder_save(a: AppHandle, s: S, id: Option<i64>, name: String, parent_id: Option<i64>) -> Res<i64> { let r = s.ctx.store.folder_save(id, &name, parent_id)?; changed(&a); Ok(r) }
#[tauri::command(async)]
fn folder_color(a: AppHandle, s: S, id: i64, color: Option<String>) -> Res<()> { s.ctx.store.folder_color(id, color.as_deref())?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn folder_delete(a: AppHandle, s: S, id: i64) -> Res<()> { s.ctx.store.folder_delete(id)?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn reorder(a: AppHandle, s: S, parent_id: Option<i64>, items: Vec<OrderItem>) -> Res<()> { s.ctx.store.reorder(parent_id, &items)?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn shortcut(a: AppHandle, s: S, folder_id: i64, host_id: i64, add: bool) -> Res<()> { s.ctx.store.shortcut(folder_id, host_id, add)?; changed(&a); Ok(()) }
/// Route servers abertos ao público, para ver a internet de fora.
#[tauri::command(async)]
fn public_routers(a: AppHandle, s: S) -> Res<()> {
    let st = &s.ctx.store;
    let name = "Roteadores públicos";
    let f = match st.tree()?.folders.into_iter().find(|f| f.name == name && f.parent_id.is_none()) { Some(f) => f.id, None => st.folder_save(None, name, None)? };
    for (addr, n) in [("route-views.routeviews.org", "RouteViews (usuário rviews)"), ("route-server.ip.att.net", "AT&T (usuário rviews)"), ("route-server.he.net", "Hurricane Electric")] {
        match st.find_host(addr, 23, "telnet")? { Some(h) => { if h.folder_id != Some(f) { st.shortcut(f, h.id, true)?; } } None => { st.host_save(None, addr, 23, "telnet", Some(n), Some(f), None)?; } }
    }
    changed(&a);
    Ok(())
}

#[derive(Serialize)]
struct Creds { credentials: Vec<Credential>, groups: Vec<Group> }
#[tauri::command(async)]
fn credentials(s: S) -> Res<Creds> { Ok(Creds { credentials: s.ctx.store.credentials()?, groups: s.ctx.store.groups()? }) }
#[tauri::command(async)]
fn credential_save(a: AppHandle, s: S, id: Option<i64>, input: CredentialInput) -> Res<i64> { let r = s.ctx.store.credential_save(id, &input)?; changed(&a); Ok(r) }
/// Usuário e senha digitados no cadastro do equipamento.
#[tauri::command(async)]
fn credential_keep(a: AppHandle, s: S, host_id: Option<i64>, input: CredentialInput) -> Res<i64> {
    let current = match host_id { Some(id) => s.ctx.store.host(id)?.credential_id, None => None };
    let r = s.ctx.store.credential_keep(current, &input)?;
    changed(&a);
    Ok(r)
}
#[tauri::command(async)]
fn credential_copy(a: AppHandle, s: S, id: i64, name: String, group_id: Option<i64>) -> Res<i64> {
    let i = CredentialInput { name, group_id, ..s.ctx.store.credential_input(id)? };
    let r = s.ctx.store.credential_save(None, &i)?;
    changed(&a);
    Ok(r)
}
#[tauri::command(async)]
fn credential_delete(a: AppHandle, s: S, id: i64) -> Res<()> { s.ctx.store.credential_delete(id)?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn group_save(a: AppHandle, s: S, id: Option<i64>, name: String) -> Res<i64> { let r = s.ctx.store.group_save(id, &name)?; changed(&a); Ok(r) }
#[tauri::command(async)]
fn group_delete(a: AppHandle, s: S, id: i64) -> Res<()> { s.ctx.store.group_delete(id)?; changed(&a); Ok(()) }
#[tauri::command(async)]
fn key_files(a: AppHandle) -> Vec<String> {
    let Ok(d) = a.path().home_dir().map(|h| h.join(".ssh")) else { return vec![] };
    let mut v: Vec<String> = fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path())
        .filter(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() < 64 * 1024) && fs::read_to_string(p).is_ok_and(|t| t.contains("PRIVATE KEY-----") || t.starts_with("PuTTY-User-Key-File-")))
        .map(|p| p.display().to_string()).collect();
    v.sort();
    v
}

/// Nunca sobrescreve: põe um número no nome.
fn write_new(dir: PathBuf, name: &str, ext: &str, data: &[u8]) -> Res<String> {
    use std::io::Write;
    fs::create_dir_all(&dir).map_err(e)?;
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '_' }).take(80).collect();
    for i in 1..1000 {
        let p = dir.join(if i == 1 { format!("{clean}.{ext}") } else { format!("{clean} ({i}).{ext}") });
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => { f.write_all(data).map_err(e)?; return Ok(p.display().to_string()); }
            Err(x) if x.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(x) => return Err(format!("não foi possível gravar o arquivo: {x}")),
        }
    }
    Err("não foi possível gravar o arquivo".into())
}
fn downloads(a: &AppHandle) -> Res<PathBuf> { a.path().download_dir().map_err(|_| "pasta Downloads não encontrada".into()) }
#[tauri::command(async)]
fn import_preview(data: Vec<u8>, password: Option<String>) -> Res<import::Parsed> { import::parse(&data, password.as_deref()) }
#[tauri::command(async)]
fn import_apply(a: AppHandle, s: S, items: Vec<import::Item>) -> Res<import::Applied> { let r = import::apply(&s.ctx.store, &items); changed(&a); r }
#[tauri::command(async)]
fn export_hosts(a: AppHandle, s: S, password: String) -> Res<String> { write_new(downloads(&a)?, "omniterm-sessoes", "omniterm", &import::export(&s.ctx.store, &password)?) }
#[tauri::command(async)]
fn export_credentials(a: AppHandle, s: S, ids: Vec<i64>, password: String) -> Res<String> { write_new(downloads(&a)?, "omniterm-credenciais", "omnicred", &import::export_credentials(&s.ctx.store, &ids, &password)?) }
#[tauri::command(async)]
fn import_credentials(a: AppHandle, s: S, data: Vec<u8>, password: String) -> Res<usize> { let r = import::import_credentials(&s.ctx.store, &data, &password); changed(&a); r }
fn backups(a: &AppHandle) -> Res<PathBuf> {
    if let Some(d) = tests() { return Ok(d.join("Backups")); }
    Ok(a.path().document_dir().map_err(|_| "pasta Documentos não encontrada".to_string())?.join("OmniTerm").join("Backups"))
}
#[derive(Serialize)]
struct Backup { file: String, at: u64, bytes: u64, locked: bool }
fn has_ext(file: &str, ext: &str) -> bool { std::path::Path::new(file).extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) }
/// Backups guardados, do mais novo para o mais antigo. Os `.txt` são de antes da criptografia.
#[tauri::command(async)]
fn backups_list(a: AppHandle) -> Res<Vec<Backup>> {
    let mut v: Vec<Backup> = fs::read_dir(backups(&a)?).into_iter().flatten().flatten().filter_map(|f| {
        let (file, m) = (f.file_name().into_string().ok()?, f.metadata().ok()?);
        let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let locked = has_ext(&file, backup::EXT);
        (m.is_file() && (locked || has_ext(&file, "txt"))).then_some(Backup { file, at, bytes: m.len(), locked })
    }).collect();
    v.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.file.cmp(&a.file)));
    Ok(v)
}
/// Só arquivo desta pasta: o nome não pode apontar para outro lugar.
fn backup_path(dir: &std::path::Path, file: &str) -> Res<PathBuf> {
    if file.contains(['/', '\\', ':']) || !(has_ext(file, backup::EXT) || has_ext(file, "txt")) { return Err("arquivo inválido".into()); }
    Ok(dir.join(file))
}
fn backup_bytes(a: &AppHandle, file: &str) -> Res<Vec<u8>> {
    let (locked, p) = (has_ext(file, backup::EXT), backup_path(&backups(a)?, file)?);
    if fs::metadata(&p).map_err(|_| "esse backup não existe mais".to_string())?.len() > 20 << 20 { return Err("arquivo grande demais para abrir".into()); }
    let d = fs::read(p).map_err(e)?;
    if locked { backup::open(&d) } else { Ok(d) }
}
#[tauri::command(async)]
fn backup_read(a: AppHandle, file: String) -> Res<String> { Ok(String::from_utf8_lossy(&backup_bytes(&a, &file)?).into_owned()) }
#[tauri::command(async)]
fn backup_save(a: AppHandle, name: String, stamp: String, content: String) -> Res<String> {
    write_new(backups(&a)?, &format!("{name} {stamp}"), backup::EXT, &backup::seal(content.as_bytes())?)
}
/// Manda os escolhidos para a Lixeira, de onde ainda dá para restaurar. Confere todos os nomes antes de mexer no primeiro.
#[tauri::command(async)]
fn backups_delete(a: AppHandle, files: Vec<String>) -> Res<usize> {
    let dir = backups(&a)?;
    let all: Vec<PathBuf> = files.iter().map(|f| backup_path(&dir, f)).collect::<Res<_>>()?;
    let all: Vec<PathBuf> = all.into_iter().filter(|p| p.is_file()).collect();
    if all.is_empty() { return Ok(0); }
    #[cfg(windows)]
    trash::delete_all(&all).map_err(|_| "não consegui mandar tudo para a Lixeira. Veja na lista o que ficou".to_string())?;
    #[cfg(not(windows))]
    for p in &all { fs::remove_file(p).map_err(e)?; }
    Ok(all.len())
}
/// Cópia legível em Downloads, para devolver a configuração ao equipamento.
#[tauri::command(async)]
fn backup_export(a: AppHandle, file: String) -> Res<String> {
    let d = backup_bytes(&a, &file)?;
    write_new(downloads(&a)?, std::path::Path::new(&file).file_stem().and_then(|s| s.to_str()).unwrap_or("backup"), "txt", &d)
}
/// Criptografa os backups antigos. Só apaga o texto depois de reabrir a cópia e ver que ela é igual.
#[tauri::command(async)]
fn backups_lock(a: AppHandle) -> Res<usize> {
    let (dir, mut n) = (backups(&a)?, 0);
    for b in backups_list(a.clone())?.into_iter().filter(|b| !b.locked) {
        let (old, plain) = (dir.join(&b.file), backup_bytes(&a, &b.file)?);
        let new = PathBuf::from(write_new(dir.clone(), b.file.rsplit_once('.').map_or(&b.file, |x| x.0), backup::EXT, &backup::seal(&plain)?)?);
        if backup::open(&fs::read(&new).map_err(e)?)? != plain { let _ = fs::remove_file(&new); return Err(format!("não consegui conferir a cópia de {}. O original ficou como estava", b.file)); }
        // a data mostrada na lista é a do arquivo
        if let (Ok(t), Ok(f)) = (fs::metadata(&old).and_then(|m| m.modified()), fs::OpenOptions::new().write(true).open(&new)) { let _ = f.set_modified(t); }
        fs::remove_file(&old).map_err(|x| format!("a cópia criptografada foi criada, mas não consegui apagar {}: {x}", b.file))?;
        n += 1;
    }
    Ok(n)
}
#[tauri::command(async)]
fn backup_key_export(a: AppHandle, password: String) -> Res<String> { write_new(downloads(&a)?, "omniterm-chave-dos-backups", "omnikey", &backup::export_key(&password)?) }
#[tauri::command(async)]
fn backup_key_import(data: Vec<u8>, password: String) -> Res<usize> { backup::import_key(&password, &data) }

#[tauri::command(async)]
fn history_list(s: S, host_id: i64) -> Res<Vec<history::Entry>> { history::list(&s.ctx.store, host_id) }
#[tauri::command(async)]
fn history_read(s: S, id: i64) -> Res<String> { history::read(&s.ctx.store, &s.ctx.history_dir, id) }
#[tauri::command(async)]
fn history_delete(s: S, id: i64) -> Res<()> { history::delete(&s.ctx.store, &s.ctx.history_dir, id) }

#[tauri::command]
async fn window_open(a: AppHandle, query: String) -> Res<()> {
    if !query.chars().all(|c| c.is_ascii_alphanumeric() || "=&.-_:%".contains(c)) { return Err("destino inválido".into()); }
    let n = a.state::<App>().windows.fetch_add(1, Ordering::Relaxed);
    WebviewWindowBuilder::new(&a, format!("w-{}-{n}", now()), WebviewUrl::App(format!("index.html?{query}").into())).title("OmniTerm").inner_size(1100.0, 720.0).disable_drag_drop_handler().enable_clipboard_access().build().map_err(|_| "não foi possível abrir a janela".to_string())?;
    Ok(())
}
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Who { Claude, Gemini }
impl Who {
    fn site(self) -> (&'static str, &'static str, &'static str) { match self { Who::Claude => ("claude", "Claude", "https://claude.ai/new"), Who::Gemini => ("gemini", "Gemini", "https://gemini.google.com/app") } }
}
/// Site do assistente dentro da janela, no lugar que a tela reservou. Não tem acesso às funções do aplicativo:
/// a permissão vale só para `main` e `w-*`, e o nome dele começa com `site-`.
#[tauri::command]
async fn site_show(w: Window, who: Who, x: f64, y: f64, width: f64, height: f64) -> Res<()> {
    let (id, _, url) = who.site();
    let label = format!("site-{id}-{}", w.label());
    let (p, s) = (LogicalPosition::new(x, y), LogicalSize::new(width.max(1.0), height.max(1.0)));
    let all = w.webviews();
    for o in all.iter().filter(|o| o.label().starts_with("site-") && o.label() != label) { let _ = o.hide(); }
    if let Some(v) = all.iter().find(|v| v.label() == label) {
        v.set_bounds(tauri::Rect { position: p.into(), size: s.into() }).map_err(e)?;
        return v.show().map_err(e);
    }
    let mut b = WebviewBuilder::new(label, WebviewUrl::External(url.parse().unwrap())).on_navigation(|u| ["https", "about", "blob"].contains(&u.scheme()));
    if let Some(d) = tests() { b = b.data_directory(d.join("janela")); }
    w.add_child(b, p, s).map(|_| ()).map_err(|_| "não foi possível abrir o site aqui dentro".into())
}
#[tauri::command]
async fn site_hide(w: Window) { for v in w.webviews().iter().filter(|v| v.label().starts_with("site-")) { let _ = v.hide(); } }
/// Volta o site para a página inicial dele.
#[tauri::command]
async fn site_home(w: Window, who: Who) -> Res<()> {
    let (id, _, url) = who.site();
    let label = format!("site-{id}-{}", w.label());
    match w.webviews().iter().find(|v| v.label() == label) { Some(v) => v.navigate(url.parse().unwrap()).map_err(e), None => Ok(()) }
}
/// O mesmo site em janela separada, também sem acesso às funções do aplicativo.
#[tauri::command]
async fn site_window(a: AppHandle, who: Who) -> Res<()> {
    let (id, title, url) = who.site();
    if let Some(w) = a.get_webview_window(id) { let _ = w.unminimize(); return w.set_focus().map_err(e); }
    let mut b = WebviewWindowBuilder::new(&a, id, WebviewUrl::External(url.parse().unwrap())).title(title).inner_size(560.0, 800.0);
    if let Some(d) = tests() { b = b.data_directory(d.join("janela")); }
    b.build().map(|_| ()).map_err(|_| "não foi possível abrir a janela".into())
}

#[tauri::command]
async fn servers_state(s: S<'_>) -> Res<Vec<servers::Status>> { s.servers.state().await }
#[tauri::command(async)]
fn server_addresses() -> Vec<(String, String)> { servers::addresses() }
#[tauri::command]
async fn server_save(s: S<'_>, kind: servers::Kind, config: servers::Config, password: Option<String>) -> Res<()> { s.servers.save(kind, config, password).await }
#[tauri::command]
async fn server_start(a: AppHandle, s: S<'_>, kind: servers::Kind) -> Res<()> { let r = s.servers.start(kind).await; let _ = a.emit("servers", ()); r }
#[tauri::command]
async fn server_stop(a: AppHandle, s: S<'_>, kind: servers::Kind) -> Res<()> { s.servers.stop(kind).await; let _ = a.emit("servers", ()); Ok(()) }
#[tauri::command]
async fn folder_pick(w: Window) -> Res<Option<String>> {
    #[cfg(windows)]
    { Ok(rfd::AsyncFileDialog::new().set_parent(&w).set_title("Escolher a pasta").pick_folder().await.map(|f| f.path().display().to_string())) }
    #[cfg(not(windows))]
    { let _ = w; Err("digite o caminho da pasta".into()) }
}

/// Redes deste computador, para sugerir na busca.
#[tauri::command(async)]
fn scan_networks() -> Vec<net::scan::Net> { net::scan::networks() }
/// Uma busca por janela: começar outra para a anterior.
#[tauri::command(async)]
fn scan_start(w: Window, s: S, range: String, ports: Vec<u16>, community: Option<String>, out: Channel<net::scan::Msg>) -> Res<()> {
    let (ips, ports) = (net::scan::range(&range)?, net::scan::check_ports(ports)?);
    s.job(&w, "scan", net::scan::scan(ips, ports, community, Arc::new(move |m| { let _ = out.send(m); })));
    Ok(())
}
/// Para um trabalho desta janela: scan, monitor, light, speed ou listen.
#[tauri::command(async)]
fn job_stop(w: Window, s: S, kind: String) { if let Some(o) = s.jobs.lock().unwrap().remove(&format!("{} {kind}", w.label())) { o.abort(); } }
/// MAC e nome de quem está atrás de um roteador da lista, com o login salvo nele.
#[tauri::command]
async fn scan_router(s: S<'_>, host_id: i64, range: String) -> Res<Vec<net::neighbors::Neighbor>> {
    let (ctx, ips) = (s.ctx.clone(), net::scan::range(&range)?.into_iter().collect());
    net::neighbors::router(&ctx, host_id, &ips).await
}
/// `light` é a luz da lista de sessões; `monitor`, a aba Monitor.
#[tauri::command(async)]
fn watch_start(w: Window, s: S, kind: String, targets: Vec<net::watch::Target>, seconds: u64, out: Channel<Vec<net::watch::Sample>>) -> Res<()> {
    if !["light", "monitor"].contains(&kind.as_str()) || targets.len() > 2000 { return Err("pedido inválido".into()); }
    s.job(&w, &kind, net::watch::watch(targets, std::time::Duration::from_secs(seconds.clamp(1, 3600)), move |v| { let _ = out.send(v); }));
    Ok(())
}
/// Mede até outro computador que esteja esperando.
#[tauri::command(async)]
fn speed_start(w: Window, s: S, host: String, port: u16, seconds: u64, streams: usize, out: Channel<net::speed::Msg>) -> Res<()> {
    s.job(&w, "speed", net::speed::client(clean_address(&host)?, port, seconds.clamp(1, 60), streams.clamp(1, 32), Arc::new(move |m| { let _ = out.send(m); })));
    Ok(())
}
#[tauri::command]
async fn speed_listen(w: Window, s: S<'_>, port: u16, out: Channel<net::speed::Msg>) -> Res<()> {
    let l = net::speed::listen(std::net::Ipv4Addr::UNSPECIFIED, port).await?;
    s.job(&w, "listen", net::speed::server(l, Arc::new(move |m| { let _ = out.send(m); })));
    Ok(())
}
/// Página do equipamento no navegador. O endereço é montado aqui, só com IP e porta.
#[tauri::command(async)]
fn web_open(ip: std::net::Ipv4Addr, port: u16, tls: bool) -> Res<()> { browse(&format!("http{}://{ip}:{port}/", if tls { "s" } else { "" })) }
fn browse(url: &str) -> Res<()> {
    #[cfg(windows)]
    let r = std::process::Command::new(format!("{}\\System32\\rundll32.exe", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))).args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    r.map(|_| ()).map_err(|_| "não foi possível abrir o navegador".into())
}

fn source(token: Option<String>) -> Res<update::Source> {
    // só na compilação de teste dá para apontar para outro endereço
    let base = if cfg!(debug_assertions) { std::env::var("OMNITERM_ATUALIZACAO").ok() } else { None };
    update::Source::new(base.as_deref().unwrap_or(update::SOURCE), token)
}
/// A versão portátil não tem o desinstalador ao lado.
fn portable() -> bool { !std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("desinstalar.exe").exists())).unwrap_or(false) }
#[derive(Serialize)]
struct UpdateInfo { version: &'static str, token: bool, portable: bool, sessions: usize }
#[tauri::command(async)]
fn update_info(s: S) -> UpdateInfo { UpdateInfo { version: env!("CARGO_PKG_VERSION"), token: update::token().ok().flatten().is_some(), portable: portable(), sessions: s.sessions.count() } }
#[derive(Serialize)]
struct UpdateFound { newer: bool, manifest: update::Manifest }
/// Com `token`, testa o código novo e só guarda se ele funcionar.
#[tauri::command(async)]
fn update_check(token: Option<String>) -> Res<UpdateFound> {
    let new = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let manifest = source(match &new { Some(t) => Some(t.clone()), None => update::token()? })?.manifest()?;
    if let Some(t) = &new { update::set_token(Some(t))?; }
    Ok(UpdateFound { newer: update::newer(&manifest.versao, env!("CARGO_PKG_VERSION")), manifest })
}
#[tauri::command(async)]
fn update_forget() -> Res<()> { update::set_token(None) }
#[tauri::command(async)]
fn update_token_page() -> Res<()> { browse(update::TOKEN_PAGE) }
#[tauri::command(async)]
fn assistant_ready(who: Who) -> Res<bool> { match who { Who::Claude => claude::has_key(), Who::Gemini => assistant::has_key() } }
/// O Gemini usa chamadas que seguram a linha de execução; o Claude, não.
async fn wait<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> { tauri::async_runtime::spawn_blocking(f).await.map_err(e)? }
#[tauri::command]
async fn assistant_key(who: Who, key: String) -> Res<Vec<String>> { match who { Who::Claude => claude::set_key(&key).await, Who::Gemini => wait(move || assistant::set_key(&key)).await } }
#[tauri::command(async)]
fn assistant_forget(who: Who) -> Res<()> { match who { Who::Claude => claude::forget(), Who::Gemini => assistant::forget() } }
#[tauri::command]
async fn assistant_models(who: Who) -> Res<Vec<String>> { match who { Who::Claude => claude::models().await, Who::Gemini => wait(assistant::models).await } }
#[tauri::command]
async fn assistant_ask(who: Who, model: String, turns: Vec<assistant::Turn>) -> Res<String> { match who { Who::Claude => claude::ask(&model, &turns).await, Who::Gemini => wait(move || assistant::ask(&model, &turns)).await } }
#[tauri::command(async)]
fn assistant_key_page(who: Who) -> Res<()> { browse(match who { Who::Claude => claude::KEY_PAGE, Who::Gemini => assistant::KEY_PAGE }) }
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> { fn drop(&mut self) { self.0.store(false, Ordering::SeqCst); } }
/// Instalado: roda o instalador e fecha. Portátil: salva o zip em Downloads e devolve o caminho.
#[tauri::command(async)]
fn update_install(a: AppHandle, s: S, progress: Channel<u8>) -> Res<Option<String>> {
    if s.updating.swap(true, Ordering::SeqCst) { return Err("a atualização já está em andamento".into()); }
    let _busy = Busy(&s.updating);
    let src = source(update::token()?)?;
    let m = src.manifest()?;
    if !update::newer(&m.versao, env!("CARGO_PKG_VERSION")) { return Err("você já tem a versão mais nova".into()); }
    let portable = portable();
    let p = if portable { &m.portatil } else { &m.instalador };
    let last = std::cell::Cell::new(255);
    let data = src.download(p, |n, all| { let v = (n.min(all) * 100 / all) as u8; if v != last.replace(v) { let _ = progress.send(v); } })?;
    if portable { return write_new(downloads(&a)?, &format!("OmniTerm {}", m.versao), "zip", &data).map(Some); }
    let file = update::save_installer(&m.instalador.arquivo, &data)?;
    std::process::Command::new(&file).args(["/S", "/ATUALIZA"]).spawn().map_err(|_| "não foi possível abrir o instalador".to_string())?;
    s.sessions.close_all();
    std::thread::sleep(std::time::Duration::from_millis(500)); // tempo para o histórico terminar de gravar
    a.exit(0);
    Ok(None)
}

/// OMNITERM_DADOS separa os dados nos testes; o normal é a pasta de dados do usuário.
fn tests() -> Option<PathBuf> { std::env::var_os("OMNITERM_DADOS").map(PathBuf::from) }

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = match tests() { Some(d) => d, None => app.path().app_local_data_dir()? };
            fs::create_dir_all(&dir)?;
            let store = Arc::new(Store::open(&dir.join("omniterm.db")).map_err(|m| format!("banco de dados: {m}"))?);
            let ctx = Ctx { store, history_dir: dir.join("historico") };
            let _ = history::prune(&ctx.store, &ctx.history_dir);
            let docs = app.path().document_dir().or_else(|_| app.path().home_dir())?;
            let share = docs.join("OmniTerm").join("Servidor");
            let servers = servers::Servers::new(dir.join("servidores.json"), share);
            app.manage(App { ctx, sessions: Default::default(), owners: Default::default(), windows: Default::default(), updating: Default::default(), servers, jobs: Default::default() });
            std::thread::spawn(|| update::clean(&std::env::temp_dir()));
            let mut w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())).title("OmniTerm").inner_size(1280.0, 800.0).min_inner_size(760.0, 480.0).disable_drag_drop_handler().enable_clipboard_access();
            // no teste, as preferências da janela também ficam separadas
            if tests().is_some() { w = w.data_directory(dir.join("janela")); }
            w.build()?;
            Ok(())
        })
        .on_window_event(|w, ev| if let tauri::WindowEvent::Destroyed = ev {
            let s = w.state::<App>();
            s.jobs.lock().unwrap().retain(|k, o| if k.split(' ').next() == Some(w.label()) { o.abort(); false } else { true });
            s.owners.lock().unwrap().retain(|(l, id)| if l == w.label() { let _ = s.sessions.send(*id, Input::Close); false } else { true });
        })
        .invoke_handler(tauri::generate_handler![session_open, session_write, session_send, session_resize, session_answer, session_record, session_close, session_break, serial_ports, session_send_secret,
            tree, host_save, host_name, host_delete, host_history, folder_save, folder_color, folder_delete, reorder, shortcut, public_routers,
            credentials, credential_save, credential_keep, credential_copy, credential_delete, group_save, group_delete, key_files,
            import_preview, import_apply, export_hosts, export_credentials, import_credentials, backup_save, backups_list, backup_read, backup_export, backups_delete, backups_lock, backup_key_export, backup_key_import, history_list, history_read, history_delete, window_open, site_show, site_hide, site_home, site_window, assistant_ready, assistant_key, assistant_forget, assistant_models, assistant_ask, assistant_key_page, servers_state, server_addresses, server_save, server_start, server_stop, folder_pick, scan_networks, scan_start, scan_router, job_stop, watch_start, speed_start, speed_listen, web_open, update_info, update_check, update_forget, update_token_page, update_install])
        .run(tauri::generate_context!())
        .expect("não foi possível abrir o OmniTerm");
}
