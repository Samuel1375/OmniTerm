import { useMemo, useState } from "react";
import { facts, fit, parseNet, split } from "./subnet";
import { useEnv } from "./ui";

const n = (x: bigint) => (x > 10n ** 15n ? `2^${x.toString(2).length - 1}` : x.toLocaleString("pt-BR"));
export function SubnetTab({ active }: { active: boolean }) {
  const { toast } = useEnv(); const [text, setText] = useState("192.168.0.0/24"); const [hosts, setHosts] = useState(""); const [into, setInto] = useState("");
  const net = useMemo(() => parseNet(text), [text]); const f = net && facts(net); const bits = net?.v === 6 ? 128 : 32;
  const to = net ? (into && Number(into) >= net.prefix ? Number(into) : Math.min(net.v === 6 && net.prefix < 64 ? 64 : net.prefix + 2, bits)) : 0; const parts = net && to > net.prefix ? split(net, to) : null;
  const copy = (t: string) => navigator.clipboard.writeText(t).then(() => toast("Copiado."), () => toast("não foi possível copiar", true));
  const row = (k: string, v: string | null) => v !== null && <div key={k}><dt>{k}</dt><dd><button className="link num" title="Copiar" onClick={() => copy(v)}>{v}</button></dd></div>;
  const need = Number(hosts), best = /^\d+$/.test(hosts) && need > 0 ? fit(need) : null;
  return <div className="term tool" style={{ display: active ? "flex" : "none" }}><div className="toolbody">
    <div className="scanbar"><label className="field"><span>Rede, IP ou IP com máscara</span><input value={text} onChange={(e) => { setText(e.target.value); setInto(""); }} placeholder="10.0.0.5/24, 10.0.0.5 255.255.255.0 ou 2001:db8::/48" spellCheck={false} /></label>
      <label className="field"><span>Quantos equipamentos precisa ligar?</span><input inputMode="numeric" value={hosts} onChange={(e) => setHosts(e.target.value.trim())} placeholder="Ex.: 50" /></label></div>
    {best !== null && <p>Para {need.toLocaleString("pt-BR")} {need === 1 ? "equipamento" : "equipamentos"}, use <b>/{best}</b>: cabem {(2 ** (32 - best) - 2).toLocaleString("pt-BR")}. {net?.v === 4 && net.prefix !== best && <button className="link" onClick={() => setText(`${text.trim().split(/[\s/]/)[0]}/${best}`)}>Usar /{best}</button>}</p>}
    {!f ? <p className="error" role="alert">{text.trim() ? "Não entendi esse endereço. Exemplos: 10.0.0.5/24 ou 10.0.0.5 255.255.255.0" : "Digite uma rede para calcular."}</p> : <>
      <dl className="facts">{row("Rede", f.network)}{row("Máscara", f.mask)}{row("Máscara curinga (ACL)", f.wildcard)}{row("Primeiro IP utilizável", f.from)}{row("Último IP utilizável", f.to)}{row("Broadcast", f.broadcast)}<div><dt>IPs utilizáveis</dt><dd>{n(f.usable)}</dd></div><div><dt>Tipo</dt><dd>{f.kind}</dd></div></dl>
      {net!.prefix < bits && <><div className="scanbar"><label className="field short"><span>Dividir em redes</span><select value={to} onChange={(e) => setInto(e.target.value)}>{Array.from({ length: bits - net!.prefix }, (_, i) => net!.prefix + i + 1).map((p) => <option key={p} value={p}>/{p}</option>)}</select></label>{parts && <p className="hint">{n(parts.total)} redes{parts.total > BigInt(parts.list.length) && `, mostrando as primeiras ${parts.list.length}`}</p>}<span className="grow" />{parts && <button onClick={() => copy(parts.list.map((x) => [x.network, x.from, x.to, x.broadcast ?? ""].join("\t")).join("\r\n"))}>Copiar lista</button>}</div>
        {parts && <div className="found"><table><thead><tr><th>Rede</th><th>Primeiro IP</th><th>Último IP</th><th>Broadcast</th></tr></thead><tbody>{parts.list.map((x) => <tr key={x.network}><td className="num">{x.network}</td><td className="num">{x.from}</td><td className="num">{x.to}</td><td className="num">{x.broadcast ?? ""}</td></tr>)}</tbody></table></div>}</>}</>}
  </div></div>;
}
