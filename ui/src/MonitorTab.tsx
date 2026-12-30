import { Channel } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { call, full, label, type Spec } from "./api";
import { Chart } from "./Chart";
import { add, ms, parseWatch, span, stats, type Sample, type Track } from "./monitor";
import { paths } from "./Sidebar";
import type { TabInfo } from "./Term";
import { Ask, Check, Menu, msg, useEnv, type MenuItem } from "./ui";

interface Item { address: string; port: number | null; name: string }
const idOf = (i: Item) => (i.port ? full(i.address, i.port) : i.address);
const saved = (): { items: Item[]; seconds: number; sound: boolean } => { try { return { items: [], seconds: 5, sound: true, ...JSON.parse(localStorage.getItem("monitor") ?? "{}") }; } catch { return { items: [], seconds: 5, sound: true }; } };
const clock = (t: number) => new Date(t).toLocaleTimeString("pt-BR");
/** Dois toques curtos: grave ao cair, agudo ao voltar. */
function beep(up: boolean) { try { const c = new AudioContext(); [0, 0.18].forEach((t) => { const o = c.createOscillator(), g = c.createGain(); o.frequency.value = up ? 880 : 330; g.gain.value = 0.12; o.connect(g).connect(c.destination); o.start(c.currentTime + t); o.stop(c.currentTime + t + 0.12); }); setTimeout(() => c.close(), 800); } catch { /* sem som neste computador */ } }

export function MonitorTab({ active, open, onInfo }: { active: boolean; open(s: Spec): void; onInfo(i: Partial<TabInfo>): void }) {
  const { tree, show, toast } = useEnv(); const [start] = useState(saved);
  const [items, setItems] = useState(start.items); const [seconds, setSeconds] = useState(start.seconds); const [sound, setSound] = useState(start.sound); const [run, setRun] = useState(start.items.length > 0);
  const [tracks, setTracks] = useState<Record<string, Track>>({}); const [log, setLog] = useState<{ at: number; name: string; up: boolean; took: number }[]>([]); const [text, setText] = useState(""); const [err, setErr] = useState(""); const [sel, setSel] = useState<string | null>(null); const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const cur = useRef({ tracks, sound }); cur.current.sound = sound;
  useEffect(() => localStorage.setItem("monitor", JSON.stringify({ items, seconds, sound })), [items, seconds, sound]);
  const key = items.map(idOf).join(" ");
  useEffect(() => {
    if (!run || !items.length) { call("job_stop", { kind: "monitor" }).catch(() => {}); return; }
    let on = true; const list = items; const out = new Channel<Sample[]>();
    out.onmessage = (v) => {
      if (!on) return; const at = Date.now(); const all = { ...cur.current.tracks }; const news: { at: number; name: string; up: boolean; took: number }[] = [];
      v.forEach((s, i) => { const id = idOf(list[i]); const old = all[id] ?? { samples: [], since: at, up: null }; const r = add(old, s, at); all[id] = r.track; if (r.event) news.push({ at, name: list[i].name || id, up: r.event === "up", took: (at - old.since) / 1000 }); });
      cur.current.tracks = all; setTracks(all);
      if (news.length) { setLog((o) => [...news.reverse(), ...o].slice(0, 200)); if (cur.current.sound) beep(news.every((x) => x.up)); const d = news.filter((x) => !x.up); if (d.length) toast(d.length === 1 ? `${d[0].name} parou de responder.` : `${d.length} equipamentos pararam de responder.`, true); }
    };
    call("watch_start", { kind: "monitor", targets: list.map((i) => ({ address: i.address, port: i.port, how: i.port ? "tcp" : "ping" })), seconds, out }).catch((x) => { if (on) { toast(msg(x), true); setRun(false); } });
    return () => { on = false; };
  }, [key, seconds, run]);
  useEffect(() => () => { call("job_stop", { kind: "monitor" }).catch(() => {}); }, []);
  const off = items.filter((i) => tracks[idOf(i)]?.up === false).length;
  useEffect(() => onInfo({ phase: !run || !items.length ? "on" : off ? "off" : "on" }), [run, off, items.length]);

  const put = (l: Item[]) => { setItems((o) => [...o, ...l.filter((n, i) => !o.some((x) => idOf(x) === idOf(n)) && l.findIndex((x) => idOf(x) === idOf(n)) === i)]); setRun(true); };
  const submit = () => { const words = text.split(/[\s,;]+/).filter(Boolean), l = words.map(parseWatch); const bad = words[l.findIndex((x) => !x)]; if (!words.length) return setErr("Digite um IP ou nome."); if (bad) return setErr(`Endereço inválido: ${bad}`); setErr(""); setText(""); put(l.map((x) => { const h = tree.hosts.find((h) => h.address === x!.address); return { ...x!, name: h ? label(h) : "" }; })); };
  const addSaved = () => show(<Ask title="Acompanhar equipamentos salvos" ok="Adicionar" onClose={() => show(null)} fields={[{ name: "f", label: "De qual pasta", value: "all", options: [["all", `Todos (${tree.hosts.length})`], ...paths(tree.folders).map(([i, p]) => [String(i), p] as [string, string])] }]}
    run={(v) => { const inF = (id: number | null): boolean => { if (v.f === "all") return true; for (let f = id; f; f = tree.folders.find((x) => x.id === f)?.parentId ?? null) if (f === Number(v.f)) return true; return false; }; const l = tree.hosts.filter((h) => inF(h.folderId)); if (!l.length) throw "não há equipamentos nessa pasta"; put(l.map((h) => ({ address: h.address, port: null, name: label(h) }))); }} />);
  const remove = (id: string) => { setItems((o) => o.filter((x) => idOf(x) !== id)); const { [id]: _, ...rest } = cur.current.tracks; cur.current.tracks = rest; setTracks(rest); if (sel === id) setSel(null); };
  const rowMenu = (i: Item): MenuItem[] => { const h = tree.hosts.find((h) => h.address === i.address); return [...(h ? [{ label: "Conectar", run: () => open({ kind: h.protocol, address: h.address, port: h.port }) }] : []), { label: "MTR", run: () => open({ kind: "net", command: `mtr ${i.address}` }) }, { label: "Tracert", run: () => open({ kind: "net", command: `tracert ${i.address}` }) }, "-", { label: "Tirar do monitor", danger: true, run: () => remove(idOf(i)) }]; };
  const points = (t?: Track) => (t?.samples ?? []).map((s) => ({ v: s.up ? (s.ms ?? 0) : null, tip: `${s.up ? ms(s.ms) : (s.error ?? "sem resposta")}, ${clock(s.at)}` }));
  const one = items.find((i) => idOf(i) === sel);

  return <div className="term tool" style={{ display: active ? "flex" : "none" }}><div className="toolbody">
    <form className="scanbar" onSubmit={(e) => { e.preventDefault(); submit(); }}><label className="field wide2"><span>IP ou nome (com :porta, testa a porta)</span><input value={text} onChange={(e) => setText(e.target.value)} placeholder="10.0.0.1, 8.8.8.8 ou servidor:443" spellCheck={false} /></label><button className="primary">Adicionar</button><button type="button" disabled={!tree.hosts.length} onClick={addSaved}>Adicionar salvos…</button>
      <label className="field short"><span>A cada</span><select value={seconds} onChange={(e) => setSeconds(Number(e.target.value))}>{[1, 2, 5, 10, 30, 60].map((s) => <option key={s} value={s}>{s} s</option>)}</select></label><button type="button" disabled={!items.length} onClick={() => setRun(!run)}>{run ? "Pausar" : "Continuar"}</button></form>
    {err && <p className="error" role="alert">{err}</p>}
    <div className="opts"><Check on={sound} set={setSound}>Tocar um som quando alguém cair ou voltar</Check>{items.length > 0 && <p role="status">{!run ? "Pausado." : off ? <b className="minus">{off} de {items.length} sem resposta</b> : `${items.length} ${items.length === 1 ? "equipamento acompanhado" : "equipamentos acompanhados"}.`}</p>}</div>
    {!items.length ? <p className="empty">Adicione os equipamentos que quer acompanhar. O gráfico mostra o tempo de resposta, e um aviso aparece quando alguém para de responder duas vezes seguidas.</p> : <div className="found"><table className="mon"><thead><tr><th>Estado</th><th>Equipamento</th><th>Agora</th><th>Média</th><th>Máximo</th><th>Perda</th><th className="spark">Tempo de resposta</th><th /></tr></thead>
      <tbody>{items.map((i) => { const id = idOf(i), t = tracks[id], s = t && stats(t); return <tr key={id} className={sel === id ? "sel" : ""} onClick={() => setSel(sel === id ? null : id)} onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, items: rowMenu(i) }); }}>
        <td className="stateof"><i className={"light" + (t?.up === true ? " up" : t?.up === false ? " down" : "")} />{t?.up === true ? "Ligado" : t?.up === false ? "Sem resposta" : "Testando"}{t && t.up !== null && <small>há {span((Date.now() - t.since) / 1000)}</small>}</td>
        <td><span className="clip" title={i.name || id}>{i.name || id}</span>{i.name && <small className="num">{id}</small>}</td><td className="num">{t && t.samples.length > 0 && (t.samples.at(-1)!.up ? ms(s!.last) : "falhou")}</td><td className="num">{s && ms(s.avg)}</td><td className="num">{s && ms(s.max)}</td><td className={"num" + (s && s.loss > 0 ? " lossy" : "")}>{s && `${s.loss.toLocaleString("pt-BR", { maximumFractionDigits: 1 })}%`}</td>
        <td className="spark"><Chart data={points(t)} slots={90} height={36} min={10} label={`Tempo de resposta de ${i.name || id}`} /></td><td><button className="icon" aria-label={`Ações de ${i.name || id}`} onClick={(e) => { e.stopPropagation(); const b = e.currentTarget.getBoundingClientRect(); setMenu({ x: b.right - 200, y: b.bottom + 4, items: rowMenu(i) }); }}>⋯</button></td></tr>; })}</tbody></table></div>}
    {one && <section className="big"><header><h2>{one.name || idOf(one)}</h2><button className="icon" aria-label="Fechar gráfico" onClick={() => setSel(null)}>✕</button></header><Chart data={points(tracks[idOf(one)])} slots={300} height={170} min={10} axis={(v) => `${v.toLocaleString("pt-BR")} ms`} label={`Tempo de resposta de ${one.name || idOf(one)}`} /><p className="hint">Últimas {Math.min(300, tracks[idOf(one)]?.samples.length ?? 0)} medidas. Traço vermelho embaixo: sem resposta.</p></section>}
    {log.length > 0 && <section className="events"><header><h3>Quedas e voltas</h3><button className="link" onClick={() => setLog([])}>Limpar</button></header>{log.map((l, i) => <div key={i}><span className="num">{clock(l.at)}</span> <i className={"light " + (l.up ? "up" : "down")} />{l.name} {l.up ? `voltou depois de ${span(l.took)}` : "parou de responder"}</div>)}</section>}
  </div>{menu && <Menu {...menu} onClose={() => setMenu(null)} />}</div>;
}
