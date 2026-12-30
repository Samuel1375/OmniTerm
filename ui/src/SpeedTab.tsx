import { Channel } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { call } from "./api";
import { Chart } from "./Chart";
import type { TabInfo } from "./Term";
import { msg, useEnv } from "./ui";

type Msg = { type: "phase"; name: string } | { type: "rate"; bps: number } | { type: "result"; name: string; bps: number; bytes: number } | { type: "log"; text: string } | { type: "error"; text: string } | { type: "end" };
const f = (n: number, d: number) => n.toLocaleString("pt-BR", { maximumFractionDigits: d });
export const rate = (bps: number): [string, string] => (bps >= 1e9 ? [f(bps / 1e9, 2), "Gbit/s"] : [f(bps / 1e6, bps < 1e8 ? 1 : 0), "Mbit/s"]);
const size = (b: number) => (b >= 1e9 ? `${f(b / 1e9, 2)} GB` : `${f(b / 1e6, 0)} MB`);

export function SpeedTab({ active, onInfo }: { active: boolean; onInfo(i: Partial<TabInfo>): void }) {
  const { toast } = useEnv(); const [run, setRun] = useState(false); const [phase, setPhase] = useState(""); const [err, setErr] = useState("");
  const [host, setHost] = useState(""); const [port, setPort] = useState("5201"); const [secs, setSecs] = useState("10"); const [streams, setStreams] = useState("4");
  const [res, setRes] = useState<Record<string, { bps: number; bytes: number }>>({}); const [live, setLive] = useState<number[]>([]); const [total, setTotal] = useState(40);
  const [ips, setIps] = useState<[string, string][]>([]); const [wait, setWait] = useState(false); const [log, setLog] = useState<{ at: string; text: string }[]>([]); const gen = useRef(0);
  useEffect(() => { onInfo({ phase: "on" }); call<[string, string][]>("server_addresses").then(setIps).catch(() => {}); return () => { gen.current++; for (const kind of ["speed", "listen"]) call("job_stop", { kind }).catch(() => {}); }; }, []);
  const busy = (on: boolean) => { setRun(on); onInfo({ phase: on ? "connecting" : "on" }); };
  const num = (s: string, a: number, b: number, what: string) => { const n = Number(s); if (!/^\d+$/.test(s.trim()) || n < a || n > b) throw `${what}: use de ${a} a ${b}`; return n; };
  const start = async () => {
    const me = ++gen.current; setErr("");
    let args: Record<string, unknown>;
    try { if (!host.trim()) throw "Digite o IP do outro computador."; args = { host: host.trim(), port: num(port, 1, 65535, "Porta"), seconds: num(secs, 1, 60, "Duração"), streams: num(streams, 1, 32, "Conexões") }; } catch (x) { return setErr(msg(x)); }
    setRes({}); setLive([]); setPhase(""); setTotal((args.seconds as number) * 4); busy(true);
    const out = new Channel<Msg>();
    out.onmessage = (m) => { if (me !== gen.current) return; if (m.type === "phase") { setPhase(m.name); setLive([]); } else if (m.type === "rate") setLive((o) => [...o, m.bps]); else if (m.type === "result") setRes((o) => ({ ...o, [m.name]: m })); else if (m.type === "error") setErr(m.text); else if (m.type === "end") { setPhase(""); busy(false); } };
    try { await call("speed_start", { ...args, out }); } catch (x) { if (me === gen.current) { setErr(msg(x)); busy(false); } }
  };
  const stop = () => { gen.current++; setPhase(""); busy(false); call("job_stop", { kind: "speed" }).catch(() => {}); };
  const listen = async () => {
    if (wait) { setWait(false); return void call("job_stop", { kind: "listen" }).catch(() => {}); }
    const out = new Channel<Msg>(); out.onmessage = (m) => { if (m.type === "log") setLog((o) => [{ at: new Date().toLocaleTimeString("pt-BR"), text: m.text }, ...o].slice(0, 100)); };
    try { await call("speed_listen", { port: num(port, 1, 65535, "Porta"), out }); setWait(true); setErr(""); } catch (x) { setErr(msg(x)); }
  };
  const card = (name: string, title: string) => { const r = res[name], on = run && phase === name; const v = on ? live.at(-1) : r?.bps; const [n, u] = v === undefined ? ["–", ""] : rate(v); return <div className={"stat" + (on ? " on" : "")}><span>{title}</span><b>{n}<small>{u}</small></b><small>{r ? `${size(r.bytes)} transferidos` : on ? "medindo…" : ""}</small></div>; };
  return <div className="term tool" style={{ display: active ? "flex" : "none" }}><div className="toolbody">
    <p className="hint">Mede a rede entre dois computadores. Do outro lado, abra o OmniTerm nesta tela e clique em “Esperar conexão”, ou rode <span className="mono">iperf3 -s</span>.</p>
        <form className="scanbar" onSubmit={(e) => { e.preventDefault(); if (!run) start(); }}><label className="field wide2"><span>IP do outro computador</span><input value={host} onChange={(e) => setHost(e.target.value)} placeholder="192.168.0.10" spellCheck={false} disabled={run} /></label><label className="field short"><span>Porta</span><input inputMode="numeric" value={port} onChange={(e) => setPort(e.target.value)} disabled={run || wait} /></label><label className="field short"><span>Segundos</span><input inputMode="numeric" value={secs} onChange={(e) => setSecs(e.target.value)} disabled={run} /></label><label className="field short"><span>Conexões</span><input inputMode="numeric" value={streams} onChange={(e) => setStreams(e.target.value)} disabled={run} /></label>{run ? <button type="button" key="stop" className="danger" onClick={stop}>Parar</button> : <button key="go" className="primary">Medir</button>}</form>
    {err && <p className="error" role="alert">{err}</p>}
    <div className="stats">{card("download", "Download")}{card("envio", "Envio")}</div>
    {live.length > 0 && <section className="big"><Chart data={live.map((v, i) => ({ v, tip: `${rate(v).join(" ")}, aos ${f((i + 1) / 4, 1)} s` }))} slots={total + 1} height={170} min={1e6} axis={(v) => rate(v).join(" ")} label="Velocidade durante a medição" /></section>}
    <section className="card"><h2>Este computador espera a conexão</h2><p>{wait ? <>Esperando na porta {port}. Do outro lado, use {ips.length ? ips.map(([ip], i) => <span key={ip}>{i > 0 && " ou "}<button className="link num" title="Copiar" onClick={() => navigator.clipboard.writeText(ip).then(() => toast("Copiado."), () => {})}>{ip}</button></span>) : "o IP deste computador"}.</> : "Enquanto estiver ligado, outro computador da rede pode medir a velocidade até aqui. O Windows pode pedir para liberar no firewall: marque só redes privadas."}</p><button className={wait ? "danger" : ""} onClick={listen}>{wait ? "Parar de esperar" : "Esperar conexão"}</button>{log.length > 0 && <div className="events">{log.map((l, i) => <div key={i}><span className="num">{l.at}</span> {l.text}</div>)}</div>}</section>
  </div></div>;
}
