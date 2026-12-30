//! Backups criptografados. A chave fica no Cofre do Windows: sem ela, ou sem a cópia dela, o arquivo não abre.
use crate::{crypt, vault, Res};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::Mutex;

pub const EXT: &str = "omnibkp";
const MAGIC: &[u8; 8] = b"OMNIBK1\0";
const NAME: &str = "backup-keys";
/// O cofre aceita até 2560 bytes por item.
const LIMIT: usize = 20;
type Key = [u8; 32];
static ONE: Mutex<()> = Mutex::new(());

fn parse(s: &str) -> Res<Vec<Key>> { s.split(',').map(|k| STANDARD.decode(k.trim()).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| "chave dos backups inválida".to_string())).collect() }
fn text(k: &[Key]) -> String { k.iter().map(|k| STANDARD.encode(k)).collect::<Vec<_>>().join(",") }
/// A primeira fecha os backups novos; as outras vieram de outros computadores.
fn keys() -> Res<Vec<Key>> { vault::get(NAME)?.map_or(Ok(vec![]), |s| parse(&s)) }
fn own() -> Res<Vec<Key>> {
    let _one = ONE.lock().unwrap();
    let k = keys()?;
    if !k.is_empty() { return Ok(k); }
    let k = vec![crypt::new_key()?];
    vault::set(NAME, &text(&k))?;
    Ok(k)
}
fn seal_with(k: &Key, plain: &[u8]) -> Res<Vec<u8>> { let mut v = MAGIC.to_vec(); v.extend(crypt::seal(k, MAGIC, plain)?); Ok(v) }
fn open_with(keys: &[Key], data: &[u8]) -> Res<Vec<u8>> {
    let body = data.strip_prefix(MAGIC).ok_or("este não é um backup do OmniTerm")?;
    keys.iter().find_map(|k| crypt::open(k, MAGIC, body).ok()).ok_or_else(|| "não consegui abrir: o backup é de outro computador ou foi alterado. Se é de outro, importe a chave dele".into())
}
pub fn seal(plain: &[u8]) -> Res<Vec<u8>> { seal_with(&own()?[0], plain) }
pub fn open(data: &[u8]) -> Res<Vec<u8>> { open_with(&keys()?, data) }
/// Cópia da chave, fechada com uma senha, para abrir os backups depois de formatar ou trocar de computador.
pub fn export_key(password: &str) -> Res<Vec<u8>> { crypt::seal_file(b'B', password, text(&own()?).as_bytes()) }
fn join(mut mine: Vec<Key>, new: Vec<Key>) -> Res<(Vec<Key>, usize)> {
    let had = mine.len();
    for k in new { if !mine.contains(&k) { mine.push(k); } }
    if mine.len() > LIMIT { return Err(format!("já há chaves demais guardadas (o máximo é {LIMIT})")); }
    let n = mine.len() - had;
    Ok((mine, n))
}
/// Junta as chaves do arquivo às daqui e devolve quantas eram novas.
pub fn import_key(password: &str, data: &[u8]) -> Res<usize> {
    let new = parse(std::str::from_utf8(&crypt::open_file(b'B', password, data)?).map_err(|_| "chave dos backups inválida")?)?;
    let _one = ONE.lock().unwrap();
    let (all, n) = join(keys()?, new)?;
    if n > 0 { vault::set(NAME, &text(&all))?; }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn so_abre_com_a_chave() {
        let (a, b) = (crypt::new_key().unwrap(), crypt::new_key().unwrap());
        let f = seal_with(&a, b"hostname R1").unwrap();
        assert!(!f.windows(8).any(|w| w == b"hostname"));
        assert_eq!(open_with(&[b, a], &f).unwrap(), b"hostname R1");
        assert!(open_with(&[b], &f).unwrap_err().contains("importe a chave"));
        assert!(open_with(&[], &f).is_err() && open_with(&[a], b"hostname R1").is_err());
        let mut bad = f.clone(); *bad.last_mut().unwrap() ^= 1;
        assert!(open_with(&[a], &bad).is_err());
    }
    #[test]
    fn junta_chaves_sem_trocar_a_daqui() {
        let (a, b) = (crypt::new_key().unwrap(), crypt::new_key().unwrap());
        assert_eq!(parse(&text(&[a, b])).unwrap(), [a, b]);
        assert_eq!(join(vec![a], vec![b, a]).unwrap(), (vec![a, b], 1));
        assert!(parse("lixo").is_err());
        assert!(text(&[a; LIMIT]).len() * 2 <= 2560);
    }
}
