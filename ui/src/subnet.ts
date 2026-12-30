/** Conta de sub-rede em BigInt: a mesma lógica serve para IPv4 e IPv6. */
export interface Net { v: 4 | 6; ip: bigint; prefix: number }
const bits = (v: 4 | 6) => (v === 4 ? 32 : 128);
const ones = (n: number) => (1n << BigInt(n)) - 1n;

export function parseIp(s: string): { v: 4 | 6; ip: bigint } | null {
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(s)) { const p = s.split(".").map(Number); return p.some((x) => x > 255) ? null : { v: 4, ip: p.reduce((a, b) => a * 256n + BigInt(b), 0n) }; }
  if (!s.includes(":") || !/^[0-9a-f:.]+$/i.test(s)) return null;
  // final em IPv4: ::ffff:192.0.2.1
  const m = /^(.*:)(\d+\.\d+\.\d+\.\d+)$/.exec(s);
  if (m) { const q = parseIp(m[2]); if (!q) return null; s = `${m[1]}${(q.ip >> 16n).toString(16)}:${(q.ip & 65535n).toString(16)}`; }
  const half = s.split("::"); if (half.length > 2) return null;
  const [a, b] = half.map((h) => (h ? h.split(":") : [])); const miss = 8 - a.length - (b?.length ?? 0);
  if (b ? miss < 1 : miss !== 0) return null;
  const w = [...a, ...Array<string>(b ? miss : 0).fill("0"), ...(b ?? [])];
  return w.every((x) => /^[0-9a-f]{1,4}$/i.test(x)) ? { v: 6, ip: w.reduce((n, x) => (n << 16n) + BigInt("0x" + x), 0n) } : null;
}
export function show(v: 4 | 6, ip: bigint): string {
  if (v === 4) return [24n, 16n, 8n, 0n].map((s) => (ip >> s) & 255n).join(".");
  const w = Array.from({ length: 8 }, (_, i) => Number((ip >> BigInt(112 - i * 16)) & 65535n));
  // encurta a maior sequência de zeros
  let at = -1, len = 1;
  for (let i = 0; i < 8; i++) { let j = i; while (j < 8 && !w[j]) j++; if (j - i > len) { at = i; len = j - i; } if (j > i) i = j; }
  const h = w.map((x) => x.toString(16));
  return at < 0 ? h.join(":") : `${h.slice(0, at).join(":")}::${h.slice(at + len).join(":")}`;
}
const maskOf = (v: 4 | 6, p: number) => (ones(p) << BigInt(bits(v) - p));
/** Aceita /24, 255.255.255.0 e a máscara curinga 0.0.0.255. */
export function parsePrefix(s: string, v: 4 | 6): number | null {
  if (/^\d{1,3}$/.test(s)) return Number(s) <= bits(v) ? Number(s) : null;
  const m = v === 4 ? parseIp(s) : null; if (!m || m.v !== 4) return null;
  for (let p = 0; p <= 32; p++) if (maskOf(4, p) === m.ip) return p;
  for (let p = 0; p <= 32; p++) if (ones(32 - p) === m.ip) return p;
  return null;
}
/** "10.0.0.5/24", "10.0.0.5 255.255.255.0", "2001:db8::/48". Sem máscara: /24 ou /64. */
export function parseNet(s: string): Net | null {
  const [a, b, c] = s.trim().split(/\s*\/\s*|\s+/); const i = parseIp(a); if (!i || c !== undefined) return null;
  const prefix = b === undefined ? (i.v === 4 ? 24 : 64) : parsePrefix(b, i.v);
  return prefix === null ? null : { ...i, prefix };
}
export function facts(n: Net) {
  const size = 1n << BigInt(bits(n.v) - n.prefix), first = n.ip & maskOf(n.v, n.prefix), last = first + size - 1n;
  // /31 e /32 não têm endereço de rede nem de broadcast (RFC 3021)
  const plain = n.v === 6 || n.prefix >= 31; const s = (x: bigint) => show(n.v, x);
  return { network: `${s(first)}/${n.prefix}`, first, last, size, mask: n.v === 4 ? s(maskOf(4, n.prefix)) : null, wildcard: n.v === 4 ? s(ones(32 - n.prefix)) : null, broadcast: plain ? null : s(last), from: s(plain ? first : first + 1n), to: s(plain ? last : last - 1n), usable: plain ? size : size - 2n, kind: kind(n) };
}
export const inside = (n: Net, ip: string): boolean => { const i = parseIp(ip), m = maskOf(n.v, n.prefix); return !!i && i.v === n.v && (i.ip & m) === (n.ip & m); };
const KINDS: [string, string][] = [["0.0.0.0/8", "Reservado"], ["10.0.0.0/8", "Privado (rede interna)"], ["100.64.0.0/10", "CGNAT (operadora)"], ["127.0.0.0/8", "Este computador (loopback)"], ["169.254.0.0/16", "Link-local (sem DHCP)"], ["172.16.0.0/12", "Privado (rede interna)"], ["192.0.2.0/24", "Documentação"], ["192.168.0.0/16", "Privado (rede interna)"], ["198.18.0.0/15", "Teste de desempenho"], ["198.51.100.0/24", "Documentação"], ["203.0.113.0/24", "Documentação"], ["224.0.0.0/4", "Multicast"], ["240.0.0.0/4", "Reservado"], ["::1/128", "Este computador (loopback)"], ["2001:db8::/32", "Documentação"], ["fc00::/7", "Privado (ULA)"], ["fe80::/10", "Link-local"], ["ff00::/8", "Multicast"], ["2000::/3", "Público"]];
export const kind = (n: Net): string => KINDS.find(([c]) => inside(parseNet(c)!, show(n.v, n.ip)))?.[1] ?? (n.v === 4 ? "Público" : "Reservado");
/** Divide em redes de `prefix`. A lista para em `max`; `total` diz quantas existem. */
export function split(n: Net, prefix: number, max = 256) {
  if (prefix < n.prefix || prefix > bits(n.v)) return null;
  const f = facts(n), total = 1n << BigInt(prefix - n.prefix), step = 1n << BigInt(bits(n.v) - prefix);
  return { total, list: Array.from({ length: Number(total < BigInt(max) ? total : BigInt(max)) }, (_, i) => facts({ v: n.v, ip: f.first + BigInt(i) * step, prefix })) };
}
/** Menor rede IPv4 em que cabem `hosts` equipamentos. */
export const fit = (hosts: number) => { for (let p = 30; p >= 0; p--) if (2 ** (32 - p) - 2 >= hosts) return p; return null; };
