//! Consulta a versão publicada: cargo run --example atualizar -- [endereço] (código de acesso em OMNITERM_TOKEN)
use omniterm_core::update::*;
fn main() {
    let base = std::env::args().nth(1).unwrap_or(SOURCE.into());
    let s = Source::new(&base, std::env::var("OMNITERM_TOKEN").ok()).unwrap();
    match s.manifest() { Ok(m) => { println!("{m:?}"); println!("{:?}", s.download(&m.instalador, |_, _| {}).map(|d| d.len())); } Err(m) => println!("erro: {m}") }
}
