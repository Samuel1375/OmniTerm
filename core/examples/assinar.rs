//! Assina a versão publicada. A chave particular fica no Cofre do Windows de quem publica, nunca no repositório.
//!   assinar chave                  cria a chave, se ainda não houver, e mostra a pública (vai em core/src/update.rs)
//!   assinar downloads/versao.json  assina a versão
//!   assinar copia ARQUIVO          guarda uma cópia da chave, fechada com senha
//!   assinar restaurar ARQUIVO      traz a chave dessa cópia para este computador
use base64::{engine::general_purpose::STANDARD, Engine};
use omniterm_core::{crypt, e, update, vault, Res};
const KEY: &str = "update-signing-key";
fn key() -> Res<Vec<u8>> { STANDARD.decode(vault::get(KEY)?.ok_or("não há chave neste computador. Use “restaurar” com a cópia dela")?).map_err(e) }
fn password() -> Res<String> { println!("Senha da cópia (12 caracteres ou mais; ela aparece na tela):"); let mut s = String::new(); std::io::stdin().read_line(&mut s).map_err(e)?; Ok(s.trim_end_matches(['\r', '\n']).into()) }
fn run() -> Res<String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["chave"] => {
            if vault::get(KEY)?.is_none() { vault::set(KEY, &STANDARD.encode(update::new_key()?.0))?; }
            Ok(STANDARD.encode(update::public(&key()?)?))
        }
        ["copia", file] => { let k = key()?; if std::path::Path::new(file).exists() { return Err("esse arquivo já existe".into()); } std::fs::write(file, crypt::seal_file(b'U', &password()?, &k)?).map_err(e)?; Ok(format!("cópia salva em {file}")) }
        ["restaurar", file] => {
            let k = crypt::open_file(b'U', &password()?, &std::fs::read(file).map_err(e)?)?;
            if STANDARD.encode(update::public(&k)?) != update::PUBLIC { return Err("essa chave não é a do OmniTerm".into()); }
            vault::set(KEY, &STANDARD.encode(k))?; Ok("chave restaurada".into())
        }
        [file] => {
            let k = key()?;
            if STANDARD.encode(update::public(&k)?) != update::PUBLIC { return Err("a chave deste computador não é a que está em core/src/update.rs".into()); }
            let mut m: update::Manifest = serde_json::from_slice(&std::fs::read(file).map_err(e)?).map_err(e)?;
            update::sign(&k, &mut m)?;
            std::fs::write(file, serde_json::to_string_pretty(&m).map_err(e)? + "\n").map_err(e)?;
            Ok(format!("versão {} assinada", m.versao))
        }
        _ => Err("use: assinar chave | copia ARQUIVO | restaurar ARQUIVO | downloads/versao.json".into()),
    }
}
fn main() { match run() { Ok(s) => println!("{s}"), Err(x) => { eprintln!("Erro: {x}"); std::process::exit(1) } } }
