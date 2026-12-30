import type { Host } from "./api";
import { label } from "./api";
// ---- cores na saída sem cor própria
const RULES: [RegExp, string][] = [
  [/\b(?:[0-9a-f]{2}[:-]){5}[0-9a-f]{2}\b|\b(?:[0-9a-f]{4}[.-]){2}[0-9a-f]{4}\b/gi, "35"],
  [/\b(?:\d{1,3}\.){3}\d{1,3}(?:\/\d{1,2})?\b/g, "36"],
  [/\b(?:(?:Ten|Hundred|Forty|TwentyFive|X)?Gig(?:abit|E)?(?:Ethernet)?|FastEthernet|Eth-Trunk|Bundle-Ether|Port-channel|Vlanif|Loopback|LoopBack|Tunnel|[gx]e|et|ae|irb|ether|sfp(?:-sfpplus)?)-?\d+(?:[/:.]\d+)*\b/g, "34"],
  [/\b(?:administratively down|down|inactive|failed|failure|errors?|denied|unreachable|timeout|notconnect|Idle)\b/gi, "31"],
  [/\b(?:up|established|full|active|connected|online|success(?:ful)?|enabled)\b/gi, "32"],
  [/\b(?:warning|init|exstart|2-?way|disabled|flapping)\b/gi, "33"],
];
export function colorize(s: string): string {
  if (s.length < 3 || s.includes("\x1b")) return s;
  const hit: [number, number, string][] = [];
  for (const [r, c] of RULES) for (const m of s.matchAll(r)) { const a = m.index, b = a + m[0].length; if (!hit.some(([x, y]) => a < y && b > x)) hit.push([a, b, c]); }
  if (!hit.length) return s;
  hit.sort((a, b) => a[0] - b[0]);
  let out = "", p = 0;
  for (const [a, b, c] of hit) { out += `${s.slice(p, a)}\x1b[${c}m${s.slice(a, b)}\x1b[39m`; p = b; }
  return out + s.slice(p);
}
export const stripAnsi = (s: string) => s.replace(/\x1b\[[0-9;?<>=! ]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[()][A-Za-z0-9]|\x1b[=>78A-Z]|[\x00\x07\x0e\x0f]/g, "");
/** O que ficou na tela, linha por linha, depois de o equipamento voltar, apagar e reescrever. */
export function screenText(raw: string): string[] {
  const out: string[] = []; let line: string[] = [], x = 0;
  const end = () => { out.push(line.join("").trimEnd()); line = []; };
  for (const m of raw.matchAll(/\x1b\[([0-9;?<>=! ]*)([@-~])|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[()][A-Za-z0-9]|\x1b[^[\]()]|\r|\n|\x08|([^\x00-\x1f\x7f]+)|\t/g)) {
    const n = Math.min(Number(m[1]) || 1, 500);
    if (m[3]) { for (const c of m[3]) { while (line.length < x) line.push(" "); line[x++] = c; } }
    else if (m[0] === "\n") end();
    else if (m[0] === "\r") x = 0;
    else if (m[0] === "\b") x = Math.max(0, x - 1);
    else if (m[0] === "\t") x += 8 - (x % 8);
    else if (m[2] === "D") x = Math.max(0, x - n);
    else if (m[2] === "C") x += n;
    else if (m[2] === "G") x = n - 1;
    else if (m[2] === "K") { if (m[1] === "2") line = []; else if (m[1] === "1") line.fill(" ", 0, x + 1); else line.length = Math.min(line.length, x); }
    else if (m[2] === "J" && m[1] === "2") { line = []; x = 0; }
  }
  end();
  return out;
}
/** Linha que o Junos e o roteador Datacom mostram em cima do prompt, no modo de configuração. */
export const EDIT = /^\s*\[edit\b[^\]]*\]\s*$/;
const PAGER = /^\s*(?:<?-+|<)\s*\(?more\b|^\s*\(?(?:press|pressione|aperte) (?:any key|qualquer tecla|space|enter)\b|^\s*(?::|\(END\))\s*$/i;
/** O equipamento parou no meio da lista e espera uma tecla. */
export const paging = (raw: string) => PAGER.test(screenText(raw.slice(-400)).at(-1) ?? "");
/** O paginador "less" chegou ao fim e só sai com q. */
export const pageKey = (raw: string) => (/^\s*\(END\)\s*$/.test(screenText(raw.slice(-400)).at(-1) ?? "") ? "q" : " ");
/** Configuração sem o comando digitado, sem as pausas de página e sem o prompt do fim. */
export function configText(raw: string, command: string, prompt: string): string {
  let l = screenText(raw).filter((s) => !PAGER.test(s) || s.length > 120);
  const at = l.slice(0, 5).findIndex((s) => s.includes(command)); if (at >= 0) l = l.slice(at + 1);
  while (l.length && (!l.at(-1)!.trim() || l.at(-1)!.trim() === prompt || EDIT.test(l.at(-1)!))) l.pop();
  while (l.length && !l[0].trim()) l.shift();
  return l.join("\n");
}
// ---- IP, AS e MAC
const num = (ip: string) => { const p = ip.split(".").map(Number); return p.length === 4 && p.every((n) => n >= 0 && n <= 255) ? ((p[0] << 24) | (p[1] << 16) | (p[2] << 8) | p[3]) >>> 0 : null; };
const NETS: [string, string][] = [
  ["255.255.255.255/32", "Broadcast limitado"], ["10.0.0.0/8", "IP privado (RFC 1918)"], ["172.16.0.0/12", "IP privado (RFC 1918)"], ["192.168.0.0/16", "IP privado (RFC 1918)"], ["100.64.0.0/10", "CGNAT, compartilhado pela operadora (RFC 6598)"],
  ["127.0.0.0/8", "Loopback: a própria máquina"], ["169.254.0.0/16", "Link-local: a placa não recebeu IP do DHCP"], ["192.0.2.0/24", "IP de documentação"], ["198.51.100.0/24", "IP de documentação"], ["203.0.113.0/24", "IP de documentação"],
  ["198.18.0.0/15", "Reservado para testes de desempenho"], ["224.0.0.0/4", "Multicast"], ["240.0.0.0/4", "Reservado (classe E)"], ["0.0.0.0/8", "“Esta rede”"], ["192.0.0.0/24", "Reservado (IETF)"],
];
export function ipInfo(ip: string): string | null {
  const n = num(ip.split("/")[0]);
  if (n === null) return null;
  for (const [net, t] of NETS) { const [b, l] = net.split("/"); const m = Number(l) === 0 ? 0 : (~0 << (32 - Number(l))) >>> 0; if (((n & m) >>> 0) === num(b)) return t; }
  return "IP público";
}
export function asInfo(a: number): string {
  if (a === 0 || a === 65535 || a === 4294967295) return "AS reservado";
  if (a === 23456) return "AS_TRANS: um AS de 32 bits visto por equipamento antigo";
  if ((a >= 64512 && a <= 65534) || (a >= 4200000000 && a <= 4294967294)) return "AS privado";
  if ((a >= 64496 && a <= 64511) || (a >= 65536 && a <= 65551)) return "AS de documentação";
  return "AS público";
}
let oui: Promise<Map<string, string>> | null = null;
export async function macInfo(mac: string): Promise<string> {
  const h = mac.replace(/[^0-9a-f]/gi, "").toUpperCase();
  const first = parseInt(h.slice(0, 2), 16);
  if (h === "FFFFFFFFFFFF") return "Broadcast: todos os equipamentos";
  if (first & 1) return "Multicast";
  if (first & 2) return "Definido por software (celular com MAC aleatório ou máquina virtual): não indica fabricante";
  oui ??= import("./oui.txt?raw").then((m) => { const r = new Map<string, string>(); for (const l of m.default.split("\n")) { const [n, p = ""] = l.split("\t"); for (let i = 0; i < p.length; i += 6) r.set(p.slice(i, i + 6), n); } return r; });
  return (await oui).get(h.slice(0, 6)) ?? "Fabricante não encontrado";
}
export interface Token { start: number; end: number; text: string; kind: "ip" | "mac" | "as" }
export function tokens(line: string): Token[] {
  const out: Token[] = [];
  const add = (r: RegExp, kind: Token["kind"]) => { for (const m of line.matchAll(r)) out.push({ start: m.index, end: m.index + m[0].length, text: m[0], kind }); };
  add(/(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.]*\d)/g, "ip");
  add(/\b(?:[0-9a-f]{2}[:-]){5}[0-9a-f]{2}\b|\b(?:[0-9a-f]{4}[.-]){2}[0-9a-f]{4}\b/gi, "mac");
  add(/\bAS ?\d{1,10}\b/g, "as");
  return out.filter((t) => t.kind !== "ip" || num(t.text) !== null);
}
export async function explain(t: Token, hosts: Host[]): Promise<string[]> {
  if (t.kind === "mac") return [await macInfo(t.text)];
  if (t.kind === "as") return [asInfo(Number(t.text.replace(/\D/g, "")))];
  const saved = hosts.filter((h) => h.address === t.text).map((h) => `Salvo como ${label(h)}`);
  return [ipInfo(t.text) ?? "", ...saved, "Ctrl+clique: pingar deste computador"].filter(Boolean);
}
// ---- colar
const HIDDEN = /[\u200b-\u200f\u202a-\u202e\u2060-\u2064\ufeff\u00ad]|[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g;
export const hidden = (s: string) => (s.match(HIDDEN) ?? []).length;
export const cleanPaste = (s: string) => s.replace(HIDDEN, "").replace(/\u00a0/g, " ").replace(/\r\n?/g, "\n");
// ---- backup: prompt e recusa
const REJECT = /invalid|unknown|unrecogni[sz]ed|incomplete command|bad command|syntax error|not allowed|denied|not valid|failed|not found/i;
/** O equipamento devolveu um erro curto no lugar da configuração. */
export const refused = (text: string) => { const n = text.split("\n").length; return n < 3 || (n < 8 && REJECT.test(text)); };
/** O prompt depois de entrar no modo de configuração: mesmo nome, com o modo no meio e outro final. */
export function samePrompt(line: string, prompt: string): boolean {
  const l = line.trim(), core = (s: string) => s.replace(/[>#$%]$/, "").replace(/\([^()]{0,80}\)/g, "").replace(/[*!\s]/g, "").replace(/:[~/]\S*$/, "");
  return l === prompt || (/[>#$%]$/.test(l) && core(prompt).length > 0 && core(l) === core(prompt));
}
/** Prompt de sistema Linux, como o do roteador Datacom: nome:~$ */
export const linuxPrompt = (p: string) => /^[\w.-]+(?:@[\w.-]+)?:[~/]\S*\s*\$$/.test(p);
export const configuring = (prompt: string) => /\(conf[^()]*\)[*!\s]*#$/i.test(prompt);
// ---- assistente: o que sai do computador e o que volta
const HID = "‹oculto›";
const WORDS = "encrypted-password|password|passwd|passphrase|pass-phrase|senha|secret|community(?:-name|-map)?|pre-shared-key|preshared-key|private-key|authentication-key|auth-key|key-string|ascii-text|hexadecimal|psk|irreversible-cipher|cipher|md5|sha1?|sha-?(?:224|256|384|512)|hmac-[\\w-]+|token|api-?key|key";
const VALUE = new RegExp(`((?:^|[\\s"'<{/;,.-])(?:[\\w.-]*[-_])?(?:${WORDS}))(\\s*=\\s*)("(?:[^"\\\\]|\\\\.)*"?|\\S+)`, "gi");
const REST = new RegExp(`((?:^|[\\s"'<{/;,.-])(?:[\\w.]*[-_])?(?:${WORDS})["']?)(\\s*[:>]\\s*|\\s+)(\\S.*)$`, "i");
/** Troca senhas, chaves e comunidades SNMP por ‹oculto›. Na dúvida, esconde. */
export function mask(raw: string): { text: string; hid: number } {
  let hid = 0; const hide = () => { hid++; return HID; };
  let t = raw.replace(/\r/g, "").replace(/\\\n\s*/g, "");
  t = t.replace(/-----BEGIN [^-\n]+-----[\s\S]*?(?:-----END [^-\n]+-----|$)/g, hide);
  t = t.split("\n").map((l) => {
    let s = l.replace(VALUE, (_, a, b) => a + b + hide());
    const m = REST.exec(s);
    if (m && m[3] !== HID && !/^=/.test(m[3])) s = s.slice(0, m.index) + m[1] + m[2] + hide();
    // resumos de senha e textos cifrados soltos, sem palavra antes
    return s.replace(/\$(?:\d{1,2}[a-z]?|sha\d+|y|argon2\w*)\$[^\s"';]+|%\^%#.*?%\^%#|%@%@.*?%@%@|(\/\/)[^\s/:@]+:[^\s/@]+@/g, (_, u) => (u ? `${u}${hide()}@` : hide()));
  }).join("\n");
  return { text: t, hid };
}
/** Separa a resposta em texto e blocos de comando. */
export function answerParts(s: string): { code: boolean; text: string }[] {
  const out: { code: boolean; text: string }[] = [];
  s.replace(/\r/g, "").split(/^[ \t]*```[^\n]*$/m).forEach((p, i) => {
    const code = i % 2 === 1;
    const text = code ? p.replace(/^\n+|\s+$/g, "").replace(/^[ \t]+/, "") : p.trim().replace(/\*\*(.+?)\*\*/g, "$1").replace(/^#{1,6}\s+/gm, "").replace(/`([^`\n]+)`/g, "$1");
    if (text) out.push({ code, text });
  });
  return out;
}
