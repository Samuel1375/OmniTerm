import { useEffect, useMemo, useState } from "react";
import { call } from "./api";
import { compare, deviceOf, hunks, type Line } from "./compare";
import { Ask, Check, Field, msg, useEnv, when } from "./ui";

interface Backup { file: string; at: number; bytes: number; locked: boolean }
const MAX = 4000;
export function CompareTab({ active }: { active: boolean }) {
  const { show, toast } = useEnv(); const [whole, setWhole] = useState<string | null>(null);
  /** Escolhidos para apagar; `null` fora do modo de apagar. */ const [marked, setMarked] = useState<string[] | null>(null);
  const [files, setFiles] = useState<Backup[] | null>(null); const [dev, setDev] = useState(""); const [a, setA] = useState(""); const [b, setB] = useState("");
  const [text, setText] = useState<[string, string] | null>(null); const [skip, setSkip] = useState(true); const [all, setAll] = useState(false); const [err, setErr] = useState("");
  const devices = useMemo(() => [...new Set((files ?? []).map((f) => deviceOf(f.file)))].sort((x, y) => x.localeCompare(y, "pt-BR")), [files]);
  const mine = useMemo(() => (files ?? []).filter((f) => !dev || deviceOf(f.file) === dev), [files, dev]);
  // do mais novo para o mais antigo: compara os dois últimos
  const choose = (d: string, l = files ?? []) => { setDev(d); const m = l.filter((f) => !d || deviceOf(f.file) === d); setB(m[0]?.file ?? ""); setA(m[1]?.file ?? ""); };
  const load = () => call<Backup[]>("backups_list").then((l) => { setErr(""); setFiles(l); const count = (d: string) => l.filter((f) => deviceOf(f.file) === d).length; const keep = dev && count(dev); if (!keep) choose(l.map((f) => deviceOf(f.file)).find((d) => count(d) > 1) ?? (l[0] ? deviceOf(l[0].file) : ""), l); else if (!l.some((f) => f.file === a) || !l.some((f) => f.file === b)) choose(dev, l); }).catch((x) => setErr(msg(x)));
  // um backup novo pode ter saído enquanto outra aba estava na frente
  useEffect(() => { if (active) load(); }, [active]);
  useEffect(() => { let on = true; setText(null); setErr(""); if (a && b) Promise.all([a, b].map((file) => call<string>("backup_read", { file }))).then(([x, y]) => on && setText([x, y]), (x) => on && setErr(msg(x))); return () => { on = false; }; }, [a, b]);
  useEffect(() => setWhole(null), [b]);
  const old = (files ?? []).filter((f) => !f.locked).length; const close = () => show(null);
  const view = () => { if (whole !== null) return setWhole(null); call<string>("backup_read", { file: b }).then((x) => { setErr(""); setWhole(x); }, (x) => setErr(msg(x))); };
  const copy = () => show(<Ask title="Salvar uma cópia em texto?" ok="Salvar em Downloads" onClose={close} text={<p>A cópia abre em qualquer programa e pode conter senhas. Use para devolver a configuração ao equipamento e apague depois.</p>} run={async () => toast(`Cópia salva: ${await call<string>("backup_export", { file: b })}`)} />);
  const lock = () => show(<Ask title={`Criptografar ${old} ${old === 1 ? "backup antigo" : "backups antigos"}?`} ok="Criptografar" onClose={close} text={<p>O OmniTerm cria a cópia criptografada, confere se ela abre igual e só então apaga o arquivo de texto.</p>} run={async () => { const n = await call<number>("backups_lock"); toast(`${n} ${n === 1 ? "backup criptografado" : "backups criptografados"}.`); load(); }} />);
  const keep = () => show(<Ask title="Guardar uma cópia da chave" ok="Salvar em Downloads" onClose={close} fields={[{ name: "p", label: "Senha para proteger a cópia", type: "password", hint: "Pelo menos 12 caracteres. Sem ela, a cópia não abre." }, { name: "q", label: "Repita a senha", type: "password" }]} text={<p>Os backups só abrem com a chave deste computador. Se você formatar ou trocar de máquina sem esta cópia, <b>perde todos eles</b>. Guarde o arquivo fora daqui, em um pendrive por exemplo.</p>} run={async (v) => { if (v.p !== v.q) throw "as senhas não são iguais"; toast(`Chave salva: ${await call<string>("backup_key_export", { password: v.p })}`); }} />);
  const bring = async (f?: File) => { if (!f) return; const data = [...new Uint8Array(await f.arrayBuffer())]; show(<Ask title="Importar a chave dos backups" ok="Importar" onClose={close} fields={[{ name: "p", label: "Senha da cópia da chave", type: "password" }]} run={async (v) => { const n = await call<number>("backup_key_import", { data, password: v.p }); toast(n ? "Chave importada. Os backups dela já abrem aqui." : "Esta chave já estava aqui."); setErr(""); load(); }} />); };
  // trocar o equipamento limpa a escolha: nada fora da vista é apagado
  useEffect(() => setMarked((m) => m && []), [dev]);
  const sel = mine.filter((f) => marked?.includes(f.file)); const n = sel.length; const plain = sel.filter((f) => !f.locked).length;
  const remove = () => show(<Ask title={`Apagar ${n} ${n === 1 ? "backup" : "backups"}?`} ok="Apagar" danger onClose={close} text={<><ul className="gone">{sel.slice(0, 8).map((f) => <li key={f.file}>{deviceOf(f.file)}, {when(f.at)}</li>)}{n > 8 && <li>e mais {n - 8}</li>}</ul><p>{n === 1 ? "Ele vai" : "Eles vão"} para a Lixeira do Windows e {n === 1 ? "some" : "somem"} de vez quando você esvaziar.{plain > 0 && ` ${plain === 1 ? "Um está" : `${plain} estão`} em texto: até lá, ainda dá para ler na Lixeira.`}</p></>} run={async () => { try { const d = await call<number>("backups_delete", { files: sel.map((f) => f.file) }); toast(`${d} ${d === 1 ? "backup foi" : "backups foram"} para a Lixeira.`); setMarked(null); } finally { load(); } }} />);
  const lines = useMemo(() => text && compare(text[0], text[1], skip), [text, skip]);
  const shown = useMemo<(Line | number)[]>(() => (lines ? (all ? lines : hunks(lines)) : []), [lines, all]);
  const count = (k: Line["kind"]) => lines?.filter((l) => l.kind === k).length ?? 0; const plus = count("add"), minus = count("del");
  const pick = (v: string, set: (s: string) => void) => <select value={v} onChange={(e) => set(e.target.value)}>{!v && <option value="">Escolha</option>}{mine.map((f) => <option key={f.file} value={f.file}>{dev ? when(f.at) : `${deviceOf(f.file)}, ${when(f.at)}`}</option>)}</select>;
  return <div className="term tool" style={{ display: active ? "flex" : "none" }}><div className="toolbody">
    {files && !files.length ? <p className="empty">Nenhum backup guardado ainda. Conecte em um equipamento e, com a aba dele aberta, escolha Ferramentas, “Fazer backup desta aba”.</p> : <>
      <div className="scanbar"><Field label="Equipamento"><select value={dev} onChange={(e) => choose(e.target.value)}><option value="">Todos</option>{devices.map((d) => <option key={d}>{d}</option>)}</select></Field><Field label="Antes">{pick(a, setA)}</Field><Field label="Depois">{pick(b, setB)}</Field><button title="Trocar o antes pelo depois" onClick={() => { setA(b); setB(a); }}>Inverter</button></div>
      <div className="opts"><Check on={skip} set={setSkip}>Ignorar data e hora de geração</Check><Check on={all} set={setAll}>Mostrar o arquivo inteiro</Check></div></>}
    <div className="opts">{b && <><button onClick={view}>{whole === null ? "Ver o backup inteiro" : "Voltar à comparação"}</button><button onClick={copy}>Salvar cópia em texto…</button><button aria-pressed={!!marked} className={marked ? "on" : ""} onClick={() => setMarked(marked ? null : [])}>{marked ? "Cancelar" : "Apagar backups…"}</button></>}<span className="grow" />{old > 0 && <button className="primary" onClick={lock}>Criptografar os antigos ({old})…</button>}<button onClick={keep}>Guardar cópia da chave…</button><label className="button">Importar chave…<input type="file" hidden accept=".omnikey" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; bring(f); }} /></label></div>
    {err && <p className="error" role="alert">{err}</p>}
    {marked && <div className="erase"><div className="opts"><Check on={n > 0 && n === mine.length} set={(v) => setMarked(v ? mine.map((f) => f.file) : [])}>Selecionar todos ({mine.length})</Check><span className="grow" /><button className="danger" disabled={!n} onClick={remove}>Apagar selecionados ({n})…</button></div>
      <div className="erasing">{mine.map((f) => <Check key={f.file} on={marked.includes(f.file)} set={(v) => setMarked(v ? [...marked, f.file] : marked.filter((x) => x !== f.file))}>{deviceOf(f.file)}, {when(f.at)}{!f.locked && " (em texto)"}</Check>)}</div></div>}
    {!marked && whole !== null && <pre className="diff whole">{whole}</pre>}
    {!marked && whole === null && files && files.length > 0 && mine.length < 2 && <p className="hint">Este equipamento só tem um backup. Faça outro depois de uma mudança para comparar.</p>}
    {!marked && whole === null && lines && a !== b && <p role="status">{plus + minus === 0 ? "Nenhuma diferença: a configuração é a mesma." : <><b className="plus">+{plus}</b> {plus === 1 ? "linha nova" : "linhas novas"}, <b className="minus">−{minus}</b> {minus === 1 ? "linha removida" : "linhas removidas"}</>}</p>}
    {!marked && whole === null && lines && (plus + minus > 0 || all) && <div className="diff">{shown.slice(0, MAX).map((l, i) => typeof l === "number" ? <div key={i} className="skip">{l} {l === 1 ? "linha igual" : "linhas iguais"}</div> : <div key={i} className={l.kind}><i>{l.a ?? ""}</i><i>{l.b ?? ""}</i><b>{l.kind === "add" ? "+" : l.kind === "del" ? "−" : ""}</b><span>{l.text || " "}</span></div>)}{shown.length > MAX && <div className="skip">Mostrando as primeiras {MAX} linhas de {shown.length}.</div>}</div>}
  </div></div>;
}
