import { useEffect, useRef, useState } from "react";
import { call } from "./api";
import { answerParts, mask } from "./smart";
import { SitePane, type Who } from "./SitePane";
import { Field, msg, useEnv } from "./ui";

interface Turn { user: boolean; text: string; /** o que aparece na tela, sem o texto anexado */ shown?: string }
export interface Source { title: string; text(): string; put(t: string): void }

const ABOUT = {
  gemini: { name: "Gemini", first: "gemini-flash-latest", model: "O primeiro segue sempre o modelo rápido mais novo do Google.", intro: "Para usar o Gemini aqui dentro, o Google pede uma chave ligada à sua conta. Você cria uma vez, no site dele.", page: "Criar a chave no Google AI Studio", to: "ao Google",
    warn: "Com chave gratuita, o Google pode usar o que você envia para melhorar os produtos dele, e pessoas podem ler. Para dados de empresa, use uma chave de projeto com cobrança ativa e tenha a autorização da empresa." },
  claude: { name: "Claude", first: "claude-opus-5-6", model: "Modelos maiores respondem melhor e custam mais.", intro: "Para usar o Claude aqui dentro, a Anthropic pede uma chave da Claude Console. Você cria uma vez, no site dela.", page: "Criar a chave na Claude Console", to: "à Anthropic",
    warn: "O uso com chave é cobrado à parte do plano do claude.ai, por quantidade de texto. Para dados de empresa, tenha a autorização da empresa." },
};
/** Painel do Claude ou do Gemini ao lado do terminal: o site deles, ou a conversa com chave, que vive só enquanto o programa está aberto. */
export function Assistant({ who, on, covered, source, onClose }: { who: Who; on: boolean; /** há caixa ou menu por cima */ covered: boolean; /** aba de terminal aberta agora */ source: Source | null; onClose(): void }) {
  const A = ABOUT[who];
  const { prefs, setPrefs, toast } = useEnv(); const site = prefs.aiSite[who], model = prefs.aiModel[who] ?? A.first;
  const pick = (v: boolean) => setPrefs({ aiSite: { ...prefs.aiSite, [who]: v } });
  const [ready, setReady] = useState<boolean | null>(null); const [key, setKey] = useState(""); const [models, setModels] = useState<string[]>([]);
  const [turns, setTurns] = useState<Turn[]>([]); const [q, setQ] = useState(""); const [extra, setExtra] = useState<{ from: string; text: string; hid: number } | null>(null);
  const [busy, setBusy] = useState(false); const [err, setErr] = useState(""); const [setup, setSetup] = useState(false);
  const end = useRef<HTMLDivElement>(null); const talk = useRef(0);
  useEffect(() => { call<boolean>("assistant_ready", { who }).then(setReady).catch((x) => { setReady(false); setErr(msg(x)); }); }, []);
  useEffect(() => { if (setup && ready && !models.length) call<string[]>("assistant_models", { who }).then(setModels).catch((x) => setErr(msg(x))); }, [setup, ready]);
  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [turns, busy, err]);

  const save = async () => { setBusy(true); setErr(""); try { setModels(await call<string[]>("assistant_key", { who, key })); setKey(""); setReady(true); setSetup(false); toast(`Chave do ${A.name} guardada no Cofre do Windows.`); } catch (x) { setErr(msg(x)); } setBusy(false); };
  const attach = () => { if (!source) return; const m = mask(source.text()); if (!m.text.trim()) return setErr("Esta aba ainda não tem texto."); setErr(""); setExtra({ from: source.title, ...m }); };
  const fresh = () => { talk.current++; setTurns([]); setExtra(null); setErr(""); setBusy(false); };
  const ask = async () => {
    const t = q.trim(); if (!t || busy) return;
    const me = talk.current; const text = extra?.text.trim() ? `${t}\n\n<terminal>\n${extra.text.replace(/<\/?terminal>/gi, "")}\n</terminal>` : t;
    const all = [...turns, { user: true, text, shown: extra?.text.trim() ? `${t}\n\n(com o texto de ${extra.from})` : t }];
    setBusy(true); setErr("");
    try { const r = await call<string>("assistant_ask", { who, model, turns: all.map(({ user, text }) => ({ user, text })) }); if (me !== talk.current) return; setTurns([...all, { user: false, text: r }]); setQ(""); setExtra(null); }
    catch (x) { if (me === talk.current) setErr(msg(x)); }
    if (me === talk.current) setBusy(false);
  };

  return <aside className="ai" aria-label={A.name} style={{ width: prefs.aiWidth, display: on ? undefined : "none" }}><header><h2>{A.name}</h2><div className="seg"><button aria-pressed={site} className={site ? "on" : ""} onClick={() => pick(true)}>Site</button><button aria-pressed={!site} className={site ? "" : "on"} onClick={() => pick(false)}>Com chave</button></div><span className="grow" />{site && <><button className="icon" title="Voltar à página inicial" aria-label="Voltar à página inicial" onClick={() => call("site_home", { who }).catch((x) => toast(msg(x), true))}>⌂</button><button className="icon" title="Abrir em janela separada" aria-label="Abrir em janela separada" onClick={() => call("site_window", { who }).then(onClose, (x) => toast(msg(x), true))}>⧉</button></>}{!site && ready && turns.length > 0 && <button onClick={fresh}>Nova conversa</button>}{!site && ready && <button onClick={() => { setSetup(!setup); setErr(""); }}>{setup ? "Voltar" : "Ajustes"}</button>}<button className="icon" aria-label={`Fechar o ${A.name}`} onClick={onClose}>✕</button></header>
    {site ? <SitePane who={who} on={on && !covered} /> : ready === false || setup ? <div className="talk">
      {ready ? <><Field label="Modelo" hint={A.model}><select value={model} onChange={(e) => setPrefs({ aiModel: { ...prefs.aiModel, [who]: e.target.value } })}>{[...new Set([A.first, model, ...models])].map((m) => <option key={m}>{m}</option>)}</select></Field>
        <footer><button className="danger" onClick={async () => { try { await call("assistant_forget", { who }); fresh(); setReady(false); setSetup(false); setModels([]); } catch (x) { setErr(msg(x)); } }}>Apagar a chave</button></footer></>
        : <><p>{A.intro}</p>
          <button onClick={() => call("assistant_key_page", { who }).catch((x) => setErr(msg(x)))}>{A.page}</button>
          <form onSubmit={(e) => { e.preventDefault(); save(); }}><Field label={`Chave do ${A.name}`} hint={`Fica no Cofre do Windows e só é enviada ${A.to}.`}><input type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} /></Field><button className="primary" disabled={busy || !key.trim()}>{busy ? "Conferindo…" : "Conferir e guardar"}</button></form></>}
      <p className="warn">{A.warn}</p>
      {err && <p className="error" role="alert">{err}</p>}</div>
    : ready && <><div className="talk">
      {!turns.length && <p className="hint">Tire dúvidas ou peça uma alteração. O {A.name} só vê o que você enviar. Ele não executa nada: os comandos vão para o terminal quando você clicar, e você confere.</p>}
      {turns.map((t, i) => t.user ? <div key={i} className="mine">{t.shown}</div> : <div key={i} className="reply">{answerParts(t.text).map((p, k) => p.code ? <Code key={k} text={p.text} source={source} /> : <p key={k}>{p.text}</p>)}</div>)}
      {busy && <p className="hint" role="status">O {A.name} está respondendo…</p>}{err && <p className="error" role="alert">{err}</p>}<div ref={end} /></div>
      <form className="ask" onSubmit={(e) => { e.preventDefault(); ask(); }}>
        {extra && <><Field label={`Texto de ${extra.from} que será enviado`} hint={`${extra.hid ? `Escondi ${extra.hid} trecho(s) que parecem senha. ` : ""}IPs e nomes continuam visíveis. Confira e apague o que não deve sair daqui.`}><textarea rows={8} className="mono" value={extra.text} spellCheck={false} onChange={(e) => setExtra({ ...extra, text: e.target.value })} /></Field><button type="button" onClick={() => setExtra(null)}>Não enviar este texto</button></>}
        <textarea rows={3} autoFocus placeholder="Sua pergunta. Não escreva senhas aqui." aria-label={`Pergunta ao ${A.name}`} value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); ask(); } }} />
        <footer>{!extra && <button type="button" disabled={!source} title={source ? "" : "Abra uma aba de terminal primeiro"} onClick={attach}>Anexar o terminal</button>}<button className="primary" disabled={busy || !q.trim()}>Enviar</button></footer></form></>}
  </aside>;
}
function Code({ text, source }: { text: string; source: Source | null }) {
  const { toast } = useEnv(); const many = text.includes("\n");
  return <div className="code"><pre>{text}</pre><footer><button onClick={() => navigator.clipboard.writeText(text).then(() => toast("Copiado."), () => toast("Não foi possível copiar.", true))}>Copiar</button>
    <button disabled={!source} title={source ? `Vai para ${source.title}. ${many ? "Você confere as linhas antes." : "Vai sem Enter."}` : "Abra uma aba de terminal primeiro"} onClick={() => source?.put(text)}>{many ? "Conferir e enviar ao terminal…" : "Escrever no terminal"}</button></footer></div>;
}
