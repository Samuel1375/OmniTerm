//! Acesso à pasta compartilhada. Nenhum caminho vindo da rede sai dela.
use crate::{random_hex, Res};
use std::{fs, io, path::{Path, PathBuf}, time::{Duration, UNIX_EPOCH}};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, time::timeout};

pub struct Root(PathBuf);
pub struct Entry { pub name: String, pub dir: bool, pub size: u64, pub mtime: i64 }

pub fn denied() -> io::Error { io::ErrorKind::PermissionDenied.into() }

/// Nomes que o Windows trata de forma especial (fluxos, dispositivos, ponto no fim).
fn good_name(s: &str) -> bool {
    let base = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str())
        || (base.starts_with("COM") || base.starts_with("LPT")) && base.chars().count() == 4 && !base.ends_with(|c: char| c.is_ascii_alphabetic());
    !s.is_empty() && !device && !s.ends_with(['.', ' ']) && !s.chars().any(|c| c.is_control() || "<>:\"|?*/\\".contains(c))
}
/// Junta a pasta atual com o caminho pedido: "/a/b". `None` se houver nome proibido.
pub fn join(cwd: &str, path: &str) -> Option<String> {
    let mut v: Vec<&str> = vec![];
    let base = if path.starts_with(['/', '\\']) { "" } else { cwd };
    for p in base.split('/').chain(path.split(['/', '\\'])) {
        match p { "" | "." => {} ".." => { v.pop(); } p if good_name(p) => v.push(p), _ => return None }
    }
    Some(format!("/{}", v.join("/")))
}

impl Root {
    pub fn new(folder: &str) -> Res<Self> {
        if folder.trim().is_empty() { return Err("escolha a pasta que vai ser compartilhada".into()); }
        let p = fs::canonicalize(folder.trim()).map_err(|_| format!("a pasta “{}” não existe ou não abre", folder.trim()))?;
        if !p.is_dir() { return Err(format!("“{}” não é uma pasta", folder.trim())); }
        Ok(Root(p))
    }
    fn raw(&self, v: &str) -> io::Result<PathBuf> {
        let v = join("/", v).ok_or_else(denied)?;
        Ok(v.split('/').filter(|s| !s.is_empty()).fold(self.0.clone(), |p, s| p.join(s)))
    }
    /// Caminho que já existe. Resolve atalhos antes de conferir se continua dentro da pasta.
    pub fn existing(&self, v: &str) -> io::Result<PathBuf> {
        let p = fs::canonicalize(self.raw(v)?)?;
        if p.starts_with(&self.0) { Ok(p) } else { Err(denied()) }
    }
    /// Caminho para criar, trocar ou apagar. A própria pasta compartilhada não pode.
    pub fn target(&self, v: &str) -> io::Result<PathBuf> {
        let p = self.raw(v)?;
        if p == self.0 { return Err(denied()); }
        let (Some(up), Some(name)) = (p.parent(), p.file_name()) else { return Err(denied()) };
        let up = fs::canonicalize(up)?;
        let p = up.join(name);
        if !up.starts_with(&self.0) || fs::symlink_metadata(&p).is_ok_and(|m| m.is_symlink()) { return Err(denied()); }
        Ok(p)
    }
    pub fn list(&self, v: &str) -> io::Result<Vec<Entry>> {
        let mut out: Vec<Entry> = fs::read_dir(self.existing(v)?)?.flatten().filter_map(|f| {
            let name = f.file_name().into_string().ok().filter(|n| good_name(n))?;
            let m = f.metadata().ok().filter(|m| m.is_file() || m.is_dir())?;
            Some(Entry { name, dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() }, mtime: mtime(&m) })
        }).collect();
        out.sort_by_key(|x| (!x.dir, x.name.to_lowercase()));
        Ok(out)
    }
}
pub fn mtime(m: &fs::Metadata) -> i64 { m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64) }

/// Recebe em um arquivo ao lado e só troca o definitivo quando chega inteiro.
pub struct Partial { tmp: PathBuf, to: PathBuf, done: bool }
impl Partial {
    pub async fn create(to: PathBuf) -> io::Result<(Partial, tokio::fs::File)> {
        if to.is_dir() { return Err(denied()); }
        let name = to.file_name().unwrap_or_default().to_string_lossy().chars().take(100).collect::<String>();
        let tmp = to.with_file_name(format!("{name}.{}.parte", random_hex(4)));
        let f = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).await?;
        Ok((Partial { tmp, to, done: false }, f))
    }
    pub async fn finish(mut self, mut f: tokio::fs::File) -> io::Result<()> {
        f.flush().await?;
        drop(f.into_std().await); // o Windows não renomeia arquivo aberto
        fs::rename(&self.tmp, &self.to)?;
        self.done = true;
        Ok(())
    }
}
impl Drop for Partial {
    fn drop(&mut self) {
        if self.done { return; }
        // em cancelamento o arquivo ainda pode estar aberto por um instante
        let tmp = self.tmp.clone();
        std::thread::spawn(move || for _ in 0..20 { if fs::remove_file(&tmp).is_ok() || !Path::new(&tmp).exists() { break; } std::thread::sleep(Duration::from_millis(100)); });
    }
}

/// Copia até o fim; desiste se ficar 60 segundos sem andar.
pub async fn copy<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(r: &mut R, w: &mut W) -> io::Result<u64> {
    let (mut buf, mut n) = (vec![0u8; 64 * 1024], 0);
    let idle = Duration::from_secs(60);
    loop {
        let k = timeout(idle, r.read(&mut buf)).await??;
        if k == 0 { w.flush().await?; return Ok(n); }
        timeout(idle, w.write_all(&buf[..k])).await??;
        n += k as u64;
    }
}

/// (ano, mês, dia, hora, minuto, segundo) em UTC.
pub fn date(t: i64) -> (i64, usize, i64, i64, i64, i64) {
    let (d, s) = (t.div_euclid(86400) + 719468, t.rem_euclid(86400));
    let era = d.div_euclid(146097);
    let doe = d.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as usize, doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60)
}
pub fn human(n: u64) -> String {
    let mut v = n as f64;
    for u in ["B", "KB", "MB", "GB"] { if v < 1024.0 { return if u == "B" { format!("{n} B") } else { format!("{v:.1} {u}").replace('.', ",") }; } v /= 1024.0; }
    format!("{v:.1} TB").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caminho_nao_sai_da_pasta() {
        assert_eq!(join("/a/b", "../c").as_deref(), Some("/a/c"));
        assert_eq!(join("/a", "../../../x").as_deref(), Some("/x"));
        assert_eq!(join("/a", "\\b\\..\\c").as_deref(), Some("/c"));
        for x in ["C:/Windows", "a:fluxo", "nul", "NUL.txt", "com1", "x/aux.h", "a.", "a*", "\\\\?\\C:\\x"] { assert!(join("/", x).is_none(), "{x}"); }
        assert!(join("/", "computador.txt").is_some());
        let d = std::env::temp_dir().join(format!("omniterm-raiz-{}", random_hex(4)));
        fs::create_dir_all(d.join("sub")).unwrap();
        let r = Root::new(d.to_str().unwrap()).unwrap();
        assert!(r.target("/").is_err() && r.target("/sub/..").is_err());
        assert!(r.existing("/sub").is_ok() && r.target("/novo.txt").is_ok() && r.target("/nada/novo.txt").is_err());
        // junção apontando para fora da pasta
        #[cfg(windows)]
        {
            let out = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(d.join("fora")).arg(std::env::var("SystemRoot").unwrap()).output().unwrap();
            assert!(out.status.success());
            assert!(r.existing("/fora/win.ini").is_err() && r.list("/fora").is_err() && r.target("/fora/x").is_err());
            fs::remove_dir(d.join("fora")).unwrap();
        }
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn datas() {
        assert_eq!(date(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(date(1709210096), (2024, 2, 29, 12, 34, 56));
    }
}
