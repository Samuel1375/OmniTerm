import { Channel } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState } from "react";
import { call, label, type Protocol, type Spec } from "./api";
import { addFound, keyOf, parsePorts, tsv, type Found, type Row } from "./found";
import { macInfo } from "./smart";
import { inside, parseNet } from "./subnet";
import type { TabInfo } from "./Term";
import { Ask, Menu, msg, useEnv, type MenuItem } from "./ui";

type Msg = ({ type: "host" } & Found) | { type: "progress"; done: number; total: number } | { type: "notice"; text: string } | { type: "end" };
const PORTS: Record<number, string> = { 21: "FTP", 22: "SSH", 23: "Telnet", 53: "DNS", 80: "HTTP", 443: "HTTPS", 445: "Arquivos", 554: "Câmera", 3389: "Área remota", 8291: "Winbox", 9100: "Impressora" };
interface Neighbor { ip: string; mac: string; name: string | null; live: boolean }
const NONE: Found = { ip: null, mac: null, name: null, ms: null, ports: null, identity: null, board: null, version: null, interface: null, about: null, own: false, gateway: false, silent: false };
const DEFAULT = "22,23,80,443,445,554,3389,8080,8291,9100";
const web = (p: number) => (p === 80 || p === 8080 ? false : p === 443 || p === 8443 ? true : null);

export function Discover({ active, open, onInfo }: { active: boolean; open(s: Spec): void; onInfo(i: Partial<TabInfo>): void }) {
  const { tree, show, toast } = useEnv();
  const [nets, setNets] = useState<{ cidr: string; name: string }[]>([]); const [range, setRange] = useState(""); const [ports, setPorts] = useState(DEFAULT);
  const [rows, setRows] = useState<Map<string, Row>>(new Map()); const [prog, setProg] = useState<[number, number] | null>(null); const [run, setRun] = useState(false); const [ran, setRan] = useState(false);
  const [err, setErr] = useState(""); const [note, setNote] = useState(""); const [filter, setFilter] = useState(""); const [vendors, setVendors] = useState<Record<string, string>>({}); const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [snmp, setSnmp] = useState(""); const [last, setLast] = useState(""); const [router, setRouter] = useState(""); const [asking, setAsking] = useState(false); const [told, setTold] = useState("");
  const gen = useRef(0); const wait = useRef<Found[]>([]); const timer = useRef(0);
  const state = (on: boolean) => { setRun(on); onInfo({ phase: on ? "connecting" : "on" }); };
  useEffect(() => {
    onInfo({ phase: "on" });
    call<{ cidr: string; name: string }[]>("scan_networks").then((n) => { setNets(n); setRange((r) => r || (n[0]?.cidr ?? "")); }).catch((x) => setErr(msg(x)));
    return () => { gen.current++; clearTimeout(timer.current); call("job_stop", { kind: "scan" }).catch(() => {}); };
  }, []);
  // junta as respostas para não redesenhar a cada pacote
  const flush = () => { timer.current = 0; const add = wait.current; wait.current = []; if (add.length) setRows((o) => { const n = new Map(o); for (const f of add) addFound(n, f); return n; }); };
  const start = async () => {
    const me = ++gen.current; setErr(""); setNote(""); setTold(""); setLast(range);
    let list: number[];
    try { list = parsePorts(ports); } catch (x) { return setErr(msg(x)); }
    clearTimeout(timer.current); timer.current = 0; wait.current = []; setRows(new Map()); setProg(null); setRan(true); state(true);
    const out = new Channel<Msg>();
    out.onmessage = (m) => {
      if (me !== gen.current) return;
      if (m.type === "host") { wait.current.push(m); timer.current ||= window.setTimeout(flush, 150); }
      else if (m.type === "progress") setProg([m.done, m.total]);
      else if (m.type === "notice") setNote(m.text);
      else { flush(); state(false); }
    };
    try { await call("scan_start", { range, ports: list, community: snmp.trim() || null, out }); } catch (x) { if (me === gen.current) { setErr(msg(x)); state(false); } }
  };
  const stop = () => { gen.current++; clearTimeout(timer.current); flush(); state(false); call("job_stop", { kind: "scan" }).catch(() => {}); };
  // o MAC não atravessa roteador: quem está em outra rede só aparece na tabela do roteador
  const far = (r: Row) => !!r.ip && !r.own && nets.length > 0 && !nets.some((n) => inside(parseNet(n.cidr)!, r.ip!));
  const lost = useMemo(() => [...rows.values()].filter((r) => !r.mac && far(r)).length, [rows, nets]);
  const routers = useMemo(() => { const gw = new Set([...rows.values()].filter((r) => r.gateway).map((r) => r.ip)); return tree.hosts.filter((h) => h.protocol === "ssh" && h.credentialId).sort((a, b) => Number(gw.has(b.address)) - Number(gw.has(a.address)) || (b.lastUsedAt ?? 0) - (a.lastUsedAt ?? 0)); }, [tree, rows]);
  const chosen = routers.find((h) => String(h.id) === router) ?? routers[0];
  const ask = async () => {
    const me = gen.current; setAsking(true); setTold("");
    try {
      const l = await call<Neighbor[]>("scan_router", { hostId: chosen.id, range: last }); if (me !== gen.current) return; let got = 0, extra = 0;
      const n = new Map(rows);
      for (const x of l) { const o = n.get(x.ip); if (!o && !x.live) continue; if (!o) extra++; else if (!o.mac) got++; addFound(n, { ...NONE, ip: x.ip, mac: o?.mac ?? x.mac, name: o?.name ? null : x.name, silent: !o }); }
      setRows(n); setTold(`${label(chosen)} informou o MAC de ${got} ${got === 1 ? "equipamento" : "equipamentos"}${extra ? ` e mostrou mais ${extra} que não ${extra === 1 ? "respondeu" : "responderam"} à busca` : ""}.`);
    } catch (x) { if (me === gen.current) setTold(msg(x)); } finally { setAsking(false); }
  };
  useEffect(() => { for (const r of rows.values()) if (r.mac && !(r.mac in vendors)) { const m = r.mac; macInfo(m).then((v) => setVendors((o) => (m in o ? o : { ...o, [m]: v }))); } }, [rows]);
  const vendor = (r: Row) => (r.mac && vendors[r.mac]) || "";
  const shortVendor = (r: Row) => { const v = vendor(r); return v.startsWith("Definido por software") ? "MAC aleatório ou virtual" : v; };
  const saved = (r: Row) => tree.hosts.filter((h) => h.address === r.ip);
  const title = (r: Row) => { const h = saved(r)[0]; return (h && (h.name ?? h.detectedName)) || r.identity || r.name || ""; };
  const list = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const n = (r: Row) => (r.ip ? r.ip.split(".").reduce((a, b) => a * 256 + Number(b), 0) : Infinity);
    return [...rows.values()].filter((r) => !q || [r.ip, r.mac, title(r), r.name, vendor(r), r.board, r.version, r.about, ...(r.ports ?? []).map((p) => `${p} ${PORTS[p] ?? ""}`)].join(" ").toLowerCase().includes(q)).sort((a, b) => n(a) - n(b) || (a.mac ?? "").localeCompare(b.mac ?? ""));
  }, [rows, filter, vendors, tree]);

  const connect = (r: Row, kind: Protocol) => { const s = saved(r).filter((h) => h.protocol === kind); open({ kind, address: r.ip!, port: s.length === 1 ? s[0].port : kind === "ssh" ? 22 : 23 }); };
  const page = (r: Row, port: number, tls: boolean) => call("web_open", { ip: r.ip, port, tls }).catch((x) => toast(msg(x), true));
  const copy = (t: string, what: string) => navigator.clipboard.writeText(t).then(() => toast(`${what} copiado.`), () => toast("não foi possível copiar", true));
  const save = (r: Row) => show(<Ask title={`Salvar ${r.ip}`} ok="Salvar" onClose={() => show(null)} fields={[{ name: "n", label: "Nome do equipamento", value: r.identity ?? r.name ?? "" }, { name: "p", label: "Conexão", value: r.ports?.includes(23) && !r.ports.includes(22) ? "telnet" : "ssh", options: [["ssh", "SSH"], ["telnet", "Telnet"]] }, { name: "f", label: "Pasta", value: "", options: [["", "Nenhuma"], ...tree.folders.map((f) => [String(f.id), f.name] as [string, string])] }]}
    run={async (v) => { await call("host_save", { host: { id: null, name: v.n, address: r.ip, port: v.p === "ssh" ? 22 : 23, protocol: v.p, folderId: v.f ? Number(v.f) : null, credentialId: null, legacy: false } }); toast("Equipamento salvo na lista."); }} />);
  const items = (r: Row): MenuItem[] => [
    ...(r.ip ? [{ label: "Conectar por SSH", run: () => connect(r, "ssh") }, { label: "Conectar por Telnet", run: () => connect(r, "telnet") },
      ...(r.ports ?? []).flatMap((p) => { const t = web(p); return t === null ? [] : [{ label: `Abrir no navegador (${t ? "https" : "http"}, porta ${p})`, run: () => page(r, p, t) }]; }), "-" as const,
      { label: "Ping contínuo", run: () => open({ kind: "net", command: `ping ${r.ip} -t` }) }, { label: "MTR", run: () => open({ kind: "net", command: `mtr ${r.ip}` }) }, "-" as const,
      { label: "Salvar na lista…", run: () => save(r) }, { label: "Copiar IP", run: () => copy(r.ip!, "IP") }] : []),
    ...(r.mac ? [{ label: "Copiar MAC", run: () => copy(r.mac!, "MAC") }] : [])];
  const chip = (r: Row, p: number) => { const t = web(p), go = p === 22 ? () => connect(r, "ssh") : p === 23 ? () => connect(r, "telnet") : t !== null ? () => page(r, p, t) : null; const n = PORTS[p] ?? String(p);
    return go ? <button key={p} className="chip" title={p === 22 || p === 23 ? `Conectar por ${n}` : `Abrir no navegador, porta ${p}`} onClick={go}>{n}</button> : <span key={p} className="chip" title={`Porta ${p} aberta`}>{n}</span>; };

  return <div className="term discover" style={{ display: active ? "flex" : "none" }}>
    <form className="scanbar" onSubmit={(e) => { e.preventDefault(); if (!run) start(); }}>
      <label className="field"><span>Rede ou intervalo</span><input value={range} onChange={(e) => setRange(e.target.value)} list="redes" placeholder="10.0.0.0/24 ou 10.0.0.1-50" spellCheck={false} disabled={run} /><datalist id="redes">{nets.map((n) => <option key={n.cidr + n.name} value={n.cidr}>{n.name}</option>)}</datalist></label>
      <label className="field"><span>Portas para testar</span><input value={ports} onChange={(e) => setPorts(e.target.value)} spellCheck={false} disabled={run} /></label>
      <label className="field short2" title="Se seus equipamentos têm SNMP ligado, informe a comunidade de leitura: traz modelo, nome e os MACs que o roteador conhece"><span>Comunidade SNMP</span><input value={snmp} onChange={(e) => setSnmp(e.target.value)} placeholder="opcional" autoComplete="off" spellCheck={false} disabled={run} /></label>
      {run ? <button type="button" key="stop" className="danger" onClick={stop}>Parar</button> : <button key="go" className="primary">Procurar</button>}
      <label className="field"><span>Filtrar</span><input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Nome, IP, fabricante ou porta" spellCheck={false} /></label>
      <button type="button" disabled={!list.length} title="Copia a tabela para colar no Excel" onClick={() => copy(tsv(list.map((r) => [r.ip ?? "", title(r), r.mac ?? "", vendor(r), [r.board, r.version].filter(Boolean).join(" ") || r.about || "", (r.ports ?? []).join(" ")])), "Lista")}>Copiar lista</button>
    </form>
    {run && <progress aria-label="Andamento da busca" {...(prog && prog[0] < prog[1] ? { value: prog[0], max: prog[1] } : {})} />}
    {err && <p className="error" role="alert">{err}</p>}{note && <p className="warn">{note}</p>}
    <p className="hint" role="status">{!ran ? "Procura em redes suas ou em que você tem autorização. MikroTik aparece até sem IP; na primeira busca, o Windows pode pedir para liberar o OmniTerm no firewall: marque só redes privadas." : `${rows.size} ${rows.size === 1 ? "equipamento encontrado" : "equipamentos encontrados"}${filter.trim() ? `, ${list.length} no filtro` : ""}${run ? prog && prog[0] < prog[1] ? `. Testando ${prog[0]} de ${prog[1]} endereços…` : ". Terminando…" : "."}`}</p>
    {ran && !run && (lost > 0 || told) && <div className="askbar"><span>{told || `${lost} ${lost === 1 ? "equipamento está" : "equipamentos estão"} em outra rede, atrás do roteador, e o MAC não chega até aqui.`}</span>{lost > 0 && (chosen ? <><select aria-label="Roteador" value={chosen.id} onChange={(e) => setRouter(e.target.value)} disabled={asking}>{routers.map((h) => <option key={h.id} value={h.id}>{label(h)} ({h.address})</option>)}</select><button disabled={asking} title="Entra por SSH com o login salvo e só consulta a tabela de endereços" onClick={ask}>{asking ? "Consultando…" : "Buscar MACs no roteador"}</button></> : <small>Para trazer, conecte uma vez no roteador por SSH, marque para salvar o login e volte aqui.</small>)}</div>}
    <div className="found"><table><thead><tr><th>IP</th><th>Nome</th><th>Fabricante e MAC</th><th>Modelo</th><th>Portas abertas</th><th>Ping</th><th /></tr></thead>
      <tbody>{list.map((r) => <tr key={keyOf(r)} onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, items: items(r) }); }}>
        <td className="ip">{r.ip ?? "sem IP"}{r.own && <small>este computador</small>}{r.gateway && <small>gateway</small>}</td>
        <td><span className="clip" title={title(r)}>{title(r)}</span>{saved(r).length > 0 && <small title={saved(r).map(label).join(", ")}>salvo na lista</small>}</td>
        <td><span className="clip" title={vendor(r)}>{shortVendor(r)}</span>{r.mac ? <small className="num">{r.mac}</small> : ran && !run && far(r) && <small>em outra rede</small>}</td>
        <td><span className="clip" title={r.board ? "" : (r.about ?? "")}>{r.board ? `MikroTik ${r.board}` : r.about}</span>{r.version && <small>RouterOS {r.version}</small>}</td>
        <td>{r.ports ? <div className="chips">{r.ports.map((p) => chip(r, p))}</div> : r.ip && run ? <small>testando…</small> : null}</td>
        <td className="num">{r.ms != null ? (r.ms < 1 ? "<1 ms" : `${Math.round(r.ms)} ms`) : r.silent ? <small title="Está na rede, mas bloqueia ping">sem ping</small> : ""}</td>
        <td><button className="icon" aria-label={`Ações de ${r.ip ?? r.mac}`} onClick={(e) => { const b = e.currentTarget.getBoundingClientRect(); setMenu({ x: b.right - 200, y: b.bottom + 4, items: items(r) }); }}>⋯</button></td></tr>)}</tbody></table>
      {ran && !run && !rows.size && !err && <p className="empty">Nenhum equipamento respondeu. Confira a rede digitada e se o cabo ou o Wi-Fi está nessa rede.</p>}</div>
    {menu && <Menu {...menu} onClose={() => setMenu(null)} />}
  </div>;
}
