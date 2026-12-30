import { useEffect, useRef, useState } from "react";
import { call, full, type ServerConfig, type ServerKind, type ServerState } from "./api";
import { Check, Field, Modal, msg, useEnv } from "./ui";

const INFO: Record<ServerKind, { name: string; about: string; warn?: string }> = {
  ftp: { name: "FTP", about: "Entrega e recebe arquivos de uma pasta deste computador.", warn: "O FTP não é criptografado: usuário, senha e arquivos passam legíveis pela rede." },
  tftp: { name: "TFTP", about: "Para firmware e backup de equipamentos de rede.", warn: "O TFTP não tem senha: qualquer um na rede lê os arquivos da pasta enquanto ele estiver ligado." },
  http: { name: "HTTP", about: "Mostra uma pasta no navegador, só para baixar.", warn: "O HTTP não é criptografado." },
  ssh: { name: "SSH / SFTP", about: "Abre o terminal deste computador com o usuário do Windows que está usando o OmniTerm. A pasta abaixo é a do SFTP." },
  telnet: { name: "Telnet", about: "Abre o terminal deste computador com o usuário do Windows que está usando o OmniTerm.", warn: "O Telnet não é criptografado: a senha e tudo o que for digitado passam legíveis pela rede. Prefira o SSH." },
};
const hour = (t: number) => new Date(t * 1000).toLocaleTimeString("pt-BR");

export function ServersBox({ onClose }: { onClose(): void }) {
  const { toast } = useEnv();
  const [list, setList] = useState<ServerState[]>([]); const [ips, setIps] = useState<[string, string][]>([]);
  const [kind, setKind] = useState<ServerKind>("ftp"); const [busy, setBusy] = useState(false); const [err, setErr] = useState("");
  const [edit, setEdit] = useState<Partial<Record<ServerKind, ServerConfig>>>({}); const [pass, setPass] = useState("");
  const log = useRef<HTMLDivElement>(null);
  const load = () => call<ServerState[]>("servers_state").then(setList).catch((x) => setErr(msg(x)));
  useEffect(() => { load(); call<[string, string][]>("server_addresses").then(setIps).catch(() => {}); const t = setInterval(load, 1000); return () => clearInterval(t); }, []);
  const s = list.find((x) => x.kind === kind);
  const lines = s?.log.length ? s.log[s.log.length - 1].at + s.log.length : 0;
  useEffect(() => { log.current?.scrollTo(0, log.current.scrollHeight); }, [lines, kind]);
  const c = edit[kind] ?? s?.config;
  const set = (p: Partial<ServerConfig>) => c && setEdit((o) => ({ ...o, [kind]: { ...c, ...p } }));
  const pick = (k: ServerKind) => { setKind(k); setPass(""); setErr(""); };
  /** Grava o que mudou neste servidor. */
  const save = async (k: ServerKind) => {
    const cfg = edit[k]; const p = k === kind ? pass : "";
    if (!cfg && !p) return;
    const v = cfg ?? list.find((x) => x.kind === k)!.config;
    if (!Number.isInteger(v.port) || v.port < 1 || v.port > 65535) throw "a porta vai de 1 a 65535";
    await call("server_save", { kind: k, config: v, password: p || null });
    setEdit((o) => ({ ...o, [k]: undefined })); if (p) setPass("");
  };
  const run = async (k: ServerKind, f: () => Promise<unknown>) => { if (k !== kind) pick(k); setBusy(true); setErr(""); try { await f(); } catch (x) { setErr(msg(x)); } await load(); setBusy(false); };
  const start = (k: ServerKind) => run(k, async () => { await save(k); await call("server_start", { kind: k }); });
  const stop = (k: ServerKind) => run(k, () => call("server_stop", { kind: k }));
  const choose = async () => { try { const p = await call<string | null>("folder_pick"); if (p) set({ folder: p }); } catch (x) { setErr(msg(x)); } };

  const login = c && (kind === "ssh" || kind === "telnet" || (kind !== "tftp" && !c.anonymous));
  const shell = kind === "ssh" || kind === "telnet";
  const std = { ftp: 21, http: 80, tftp: 69, ssh: 22, telnet: 23 }[kind];
  const link = (ip: string) => kind === "tftp" ? full(ip, c!.port) : kind === "ssh" || kind === "telnet" ? `${kind} ${ip}${c!.port === std ? "" : `, porta ${c!.port}`}` : `${kind}://${ip}${c!.port === std ? "" : `:${c!.port}`}/`;
  const reach = !c ? [] : c.listen ? [c.listen] : ips.map((x) => x[0]).filter((x) => !x.startsWith("127.") && !x.startsWith("169.254."));
  return <Modal title="Servidores" wide onClose={onClose}><div className="split servers"><div className="list">
      {list.map((x) => <div key={x.kind} className={"server" + (x.kind === kind ? " sel" : "")}><button className="item" onClick={() => pick(x.kind)}><i className={"state" + (x.running ? " on" : "")} /><span className="name">{INFO[x.kind].name}</span><small>{x.running ? `porta ${x.config.port}${x.clients ? `, ${x.clients} conectado(s)` : ""}` : "parado"}</small></button>
        <button disabled={busy} className={x.running ? "danger" : ""} aria-label={`${x.running ? "Parar" : "Ligar"} ${INFO[x.kind].name}`} onClick={() => (x.running ? stop : start)(x.kind)}>{x.running ? "Parar" : "Ligar"}</button></div>)}
      <p className="hint">Os servidores param quando o OmniTerm é fechado. Na primeira vez, o Windows pode pedir para liberar o OmniTerm no firewall: marque só redes privadas.</p></div>
    {s && c && <div className="detail"><p>{INFO[kind].about}</p>{INFO[kind].warn && <p className="warn">{INFO[kind].warn}</p>}
      <fieldset disabled={s.running || busy}>
        <div className="row"><Field label="Porta"><input inputMode="numeric" value={c.port || ""} onChange={(e) => set({ port: Number(e.target.value.replace(/\D/g, "")) })} /></Field>
          <Field label="Escutar em" hint={c.listen ? undefined : "Aparece em todas as redes deste computador. Escolha só a rede do equipamento, se puder."}><select value={c.listen} onChange={(e) => set({ listen: e.target.value })}><option value="">Todas as redes</option>{ips.map(([ip, n]) => <option key={ip} value={ip}>{ip.startsWith("127.") ? `${ip} (só este computador)` : `${ip} (${n})`}</option>)}{c.listen && !ips.some((x) => x[0] === c.listen) && <option value={c.listen}>{c.listen} (não encontrado)</option>}</select></Field></div>
        {kind !== "telnet" && <div className="row"><Field label={kind === "ssh" ? "Pasta do SFTP" : "Pasta compartilhada"}><input value={c.folder} spellCheck={false} onChange={(e) => set({ folder: e.target.value })} /></Field><button type="button" className="again" onClick={choose}>Escolher…</button></div>}
        {(kind === "ftp" || kind === "http") && <Check on={c.anonymous} set={(anonymous) => set({ anonymous })}>Entrar sem usuário e senha</Check>}
        {c.anonymous && <p className="warn">Sem senha, qualquer pessoa na rede acessa a pasta enquanto ele estiver ligado.</p>}
        {login && <div className="row"><Field label="Usuário"><input value={c.user} autoComplete="off" spellCheck={false} onChange={(e) => set({ user: e.target.value })} /></Field><Field label="Senha"><input type="password" autoComplete="new-password" value={pass} placeholder={s.hasPassword ? "salva; digite para trocar" : "pelo menos 8 caracteres"} onChange={(e) => setPass(e.target.value)} /></Field></div>}
        {login && <p className="hint">Usuário e senha só deste servidor. Não use a senha do Windows.</p>}
        {kind !== "telnet" && kind !== "http" && <Check on={c.write} set={(write) => set({ write })}>{kind === "tftp" ? "Permitir receber arquivos (substitui o que tiver o mesmo nome)" : `Permitir enviar, trocar e apagar arquivos${kind === "ssh" ? " pelo SFTP" : ""}`}</Check>}
        {shell && <Field label="Terminal"><select value={c.shell} onChange={(e) => set({ shell: e.target.value })}><option value="powershell">PowerShell</option><option value="cmd">Prompt de comando</option></select></Field>}
      </fieldset>
      {err && <p className="error" role="alert">{err}</p>}
      {s.running ? <><p>Acesse por: {reach.map((ip) => <b className="mono" key={ip}>{link(ip)} </b>)}</p>{kind === "ssh" && s.fingerprint && <p className="hint">Impressão digital: <span className="mono">{s.fingerprint}</span></p>}</>
        : (edit[kind] || pass) && <footer><button disabled={busy} onClick={() => { setEdit((o) => ({ ...o, [kind]: undefined })); setPass(""); }}>Desfazer</button><button disabled={busy} onClick={() => run(kind, () => save(kind).then(() => toast("Configuração salva.")))}>Salvar</button></footer>}
      <div className="transcript" ref={log} aria-label="Atividade">{s.log.length ? s.log.map((l, i) => <div key={i}>{hour(l.at)}  {l.text}</div>) : "A atividade deste servidor aparece aqui."}</div></div>}
  </div></Modal>;
}
