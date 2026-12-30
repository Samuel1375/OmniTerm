//! Perguntas ao Claude com a chave da própria pessoa, pela biblioteca oficial. Mesmas regras do Gemini.
use crate::{assistant::{Turn, MAX, RULES}, e, vault, Res};
use anthropic::{types::{beta::messages::{BetaFallbacksParam, BetaMessageParam, BetaStopReason, MessageCreateParams}, models::ModelListParams}, ApiErrorKind, CallError, Client};
use std::time::Duration;

pub const KEY_PAGE: &str = "https://platform.claude.com/settings/keys";
const KEY: &str = "claude";
const MODEL: &str = "claude-opus-5-6";

pub fn has_key() -> Res<bool> { Ok(vault::get(KEY)?.is_some()) }
pub fn forget() -> Res<()> { vault::delete(KEY) }
fn valid(k: &str) -> bool { k.starts_with("sk-ant-") && (20..=300).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) }
fn key() -> Res<String> { vault::get(KEY)?.ok_or_else(|| "cadastre a chave do Claude primeiro".into()) }
/// Só a chave guardada aqui: nada é lido das variáveis do Windows.
#[allow(deprecated)]
fn client(key: &str, base: Option<&str>) -> Res<Client> {
    // a mesma criptografia do resto do programa; repetir a escolha não faz mal
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut b = Client::builder().timeout(Duration::from_secs(180)).max_retries(1);
    if let Some(u) = base { b = b.base_url(u); }
    b.api_key(key).build().map_err(e)
}
/// Só guarda a chave depois que a Anthropic a aceita.
pub async fn set_key(k: &str) -> Res<Vec<String>> {
    let k = k.trim();
    if !valid(k) { return Err("isso não parece uma chave do Claude. Ela começa com sk-ant-; copie inteira, sem espaços".into()); }
    let l = list(&client(k, None)?).await?;
    vault::set(KEY, k)?;
    Ok(l)
}
pub async fn models() -> Res<Vec<String>> { list(&client(&key()?, None)?).await }
pub async fn ask(model: &str, turns: &[Turn]) -> Res<String> { send(&client(&key()?, None)?, model, turns).await }

fn failure(x: CallError) -> String {
    match x {
        CallError::Api(a) => {
            let text: String = a.message().unwrap_or("sem detalhes").chars().filter(|c| !c.is_control()).take(200).collect();
            match a.kind() {
                ApiErrorKind::Authentication => "a Anthropic não aceitou a chave. Confira se ela foi copiada inteira ou crie outra".into(),
                ApiErrorKind::PermissionDenied => "esta chave não tem permissão para isso. Veja na Claude Console".into(),
                ApiErrorKind::NotFound => "esse modelo não está disponível para a sua chave. Escolha outro".into(),
                ApiErrorKind::RateLimit => "o limite de uso da sua chave acabou por enquanto. Espere um pouco ou veja a Claude Console".into(),
                _ if text.contains("credit balance") => "a conta da Claude Console está sem crédito. O plano do claude.ai é cobrado à parte e não vale aqui".into(),
                _ if a.status().is_server_error() => "o Claude está sobrecarregado agora. Tente de novo daqui a pouco".into(),
                _ => format!("o Claude respondeu com um erro: {text}"),
            }
        }
        CallError::Timeout(_) => "o Claude demorou demais para responder. Tente de novo".into(),
        CallError::Connection(_) => "não consegui falar com o Claude. Confira a internet e se a rede libera api.anthropic.com".into(),
        _ => "não entendi a resposta do Claude. Tente de novo".into(),
    }
}
async fn list(c: &Client) -> Res<Vec<String>> {
    let p = c.models().list(ModelListParams::new().limit(100)).await.map_err(failure)?;
    let mut l: Vec<String> = p.data.into_iter().map(|m| m.id).filter(|m| m != MODEL).collect();
    l.insert(0, MODEL.into());
    Ok(l)
}
/// Modelos em que a Anthropic pode passar para outro quando o filtro de segurança recusa sem motivo.
fn falls_back(m: &str) -> bool { ["claude-opus-5", "claude-fable-5", "claude-sonnet-5-5", "claude-sonnet-5-6"].iter().any(|p| m.starts_with(p)) }
async fn send(c: &Client, model: &str, turns: &[Turn]) -> Res<String> {
    let model = if model.is_empty() { MODEL } else { model };
    if !turns.last().is_some_and(|t| t.user && !t.text.trim().is_empty()) { return Err("escreva a pergunta".into()); }
    if turns.iter().map(|t| t.text.len()).sum::<usize>() > MAX { return Err("a conversa ficou grande demais. Comece uma nova ou anexe menos texto".into()); }
    let m: Vec<BetaMessageParam> = turns.iter().map(|t| if t.user { BetaMessageParam::user(t.text.as_str()) } else { BetaMessageParam::assistant(t.text.as_str()) }).collect();
    let mut p = MessageCreateParams::new(model, m, 16000).system(RULES);
    if falls_back(model) { p = p.add_beta("server-side-fallback-2026-07-01").fallbacks(BetaFallbacksParam::Default); }
    let r = c.beta().messages().create(p).await.map_err(failure)?;
    let t = r.text();
    let cut = matches!(r.stop_reason, Some(BetaStopReason::MaxTokens));
    if matches!(r.stop_reason, Some(BetaStopReason::Refusal)) || t.trim().is_empty() { return Err(if cut { "a resposta passou do limite. Faça uma pergunta menor" } else { "o Claude não respondeu a esta pergunta. Tente escrever de outro jeito" }.into()); }
    Ok(if cut { format!("{t}\n\n(A resposta foi cortada no limite de tamanho.)") } else { t })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::tests::server;
    use serde_json::Value;
    fn t(user: bool, text: &str) -> Turn { Turn { user, text: text.into() } }
    fn answer(stop: &str, text: &str) -> String { format!(r#"{{"id":"m","type":"message","role":"assistant","model":"claude-opus-5-6","content":[{{"type":"thinking","thinking":"","signature":"x"}},{{"type":"text","text":"{text}","citations":null}}],"stop_reason":"{stop}","stop_sequence":null,"usage":{{"input_tokens":1,"output_tokens":1}}}}"#) }
    #[tokio::test]
    async fn pergunta_e_resposta() {
        let (b, h) = server(200, &answer("end_turn", "Use show ip"));
        assert_eq!(send(&client("chave-de-teste", Some(&b)).unwrap(), "", &[t(true, "oi"), t(false, "olá"), t(true, "ver ip")]).await.unwrap(), "Use show ip");
        let got = h.join().unwrap();
        assert!(got.starts_with("POST /v1/messages"), "{got}");
        let head = got.to_ascii_lowercase();
        assert!(head.contains("authorization: bearer chave-de-teste") && !head.lines().next().unwrap().contains("chave") && head.contains("server-side-fallback-2026-07-01"), "{head}");
        let v: Value = serde_json::from_str(got.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!((v["model"].as_str(), v["fallbacks"].as_str(), v["messages"][1]["role"].as_str(), v["messages"].as_array().unwrap().len()), (Some(MODEL), Some("default"), Some("assistant"), 3));
    }
    #[tokio::test]
    async fn erros_claros() {
        for (code, body, want) in [(401, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#.to_string(), "não aceitou a chave"), (400, r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low"}}"#.into(), "sem crédito"), (200, answer("refusal", ""), "não respondeu")] {
            let (b, h) = server(code, &body);
            let x = send(&client("k", Some(&b)).unwrap(), "claude-haiku-5-5", &[t(true, "oi")]).await.unwrap_err();
            assert!(x.contains(want), "{x}");
            h.join().unwrap();
        }
        assert!(!valid("AIzaSyabcdefghijklmnopqrst") && !valid("sk-ant-com espaço no meio dela") && valid("sk-ant-api03-abcdefghijk_-"));
    }
}
