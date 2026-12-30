import { useMemo, useRef, useState } from "react";
import { full, label, parseTarget, type Host, type Spec } from "./api";
import { paths } from "./Sidebar";
import { Modal, useEnv } from "./ui";

export interface Action { label: string; words: string; run(): void }
interface Hit { key: string; label: string; note: string; run(): void; light?: boolean; host?: boolean }
const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
/** Ctrl+K: acha equipamento, ferramenta ou conecta no endereço digitado. */
export function Finder({ actions, open, onClose }: { actions: Action[]; open(s: Spec): void; onClose(): void }) {
  const { tree, lights } = useEnv(); const [q, setQ] = useState(""); const [at, setAt] = useState(0); const list = useRef<HTMLDivElement>(null);
  const hits = useMemo<Hit[]>(() => {
    const w = plain(q).split(/\s+/).filter(Boolean), where = new Map(paths(tree.folders)); const has = (t: string) => { const p = plain(t); return w.every((x) => p.includes(x)); };
    const host = (h: Host): Hit => ({ key: `h${h.id}`, label: label(h), note: [full(h.address, h.port), h.protocol.toUpperCase(), h.folderId ? where.get(h.folderId) : ""].filter(Boolean).join(" · "), light: lights[h.id], host: true, run: () => open({ kind: h.protocol, address: h.address, port: h.port }) });
    const hosts = tree.hosts.filter((h) => has(`${label(h)} ${h.name ?? ""} ${h.detectedName ?? ""} ${full(h.address, h.port)} ${h.protocol} ${h.folderId ? where.get(h.folderId) : ""}`)).sort((a, b) => (b.lastUsedAt ?? 0) - (a.lastUsedAt ?? 0)).slice(0, w.length ? 40 : 6).map(host);
    const tools = actions.filter((a) => has(`${a.label} ${a.words}`)).map((a, i) => ({ key: `a${i}`, label: a.label, note: "Ferramenta", run: a.run }));
    // só oferece endereço que parece endereço: "10.0.0.1" ou "site.com"
    const t = /[.:]/.test(q) ? parseTarget(q, "ssh") : null; const tel = t && parseTarget(q, "telnet");
    const direct: Hit[] = t && !tree.hosts.some((h) => h.address === t.address && h.port === t.port) ? [{ key: "ssh", label: `Conectar por SSH em ${t.address}`, note: `porta ${t.port}`, run: () => open({ kind: "ssh", ...t }) }, { key: "tel", label: `Conectar por Telnet em ${t.address}`, note: `porta ${tel!.port}`, run: () => open({ kind: "telnet", ...tel! }) }] : [];
    const ping: Hit[] = t ? [{ key: "ping", label: `Ping em ${t.address}`, note: "Ferramenta", run: () => open({ kind: "net", command: `ping ${t.address} -t` }) }] : [];
    return [...hosts, ...direct, ...ping, ...tools];
  }, [q, tree, lights]);
  const i = Math.min(at, hits.length - 1);
  const go = (n: number) => { setAt(n); list.current?.children[n]?.scrollIntoView({ block: "nearest" }); };
  const use = (h?: Hit) => { if (h) { onClose(); h.run(); } };
  return <Modal title="Busca rápida" onClose={onClose}><input autoFocus role="combobox" aria-expanded aria-controls="achados" aria-activedescendant={hits[i] ? `achado-${hits[i].key}` : undefined} aria-label="Equipamento, IP ou ferramenta" placeholder="Equipamento, IP, pasta ou ferramenta" value={q} spellCheck={false} onChange={(e) => { setQ(e.target.value); go(0); }}
    onKeyDown={(e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); if (hits.length) go((i + (e.key === "ArrowDown" ? 1 : -1) + hits.length) % hits.length); } if (e.key === "Enter") { e.preventDefault(); use(hits[i]); } }} />
    <div className="hits" id="achados" role="listbox" ref={list}>{hits.map((h, n) => <div key={h.key} id={`achado-${h.key}`} role="option" aria-selected={n === i} className={"item" + (n === i ? " sel" : "")} onMouseMove={() => n !== i && setAt(n)} onClick={() => use(h)}>{h.host && <i className={"light" + (h.light === true ? " up" : h.light === false ? " down" : "")} />}<span className="name">{h.label}</span><small>{h.note}</small></div>)}{!hits.length && <p className="empty">Nada encontrado.</p>}</div></Modal>;
}
