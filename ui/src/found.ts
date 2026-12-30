/** Uma notícia da busca. Campo vazio quer dizer “sem novidade”. */
export interface Found { ip: string | null; mac: string | null; name: string | null; ms: number | null; ports: number[] | null; identity: string | null; board: string | null; version: string | null; interface: string | null; about: string | null; own: boolean; gateway: boolean; silent: boolean }
export type Row = Found;
export const keyOf = (r: Found) => r.ip ?? r.mac ?? "";
/** Junta ping, ARP, portas e anúncio MikroTik do mesmo equipamento em uma linha. */
export function addFound(m: Map<string, Row>, f: Found) {
  let key = keyOf(f);
  if (!key) return;
  // sem IP: pode ser um equipamento que já está na lista. Com IP: pode ter chegado antes só pelo MAC
  if (!f.ip) { for (const [k, r] of m) if (r.mac === f.mac) { key = k; break; } }
  else if (f.mac && m.has(f.mac)) { const old = m.get(f.mac)!; m.delete(f.mac); if (!m.has(key)) m.set(key, old); }
  const o = m.get(key);
  if (!o) { m.set(key, { ...f }); return; }
  const n = { ...o } as Row & Record<string, unknown>;
  for (const [k, v] of Object.entries(f)) if (v !== null && v !== false && v !== undefined) n[k] = v;
  if (n.ms !== null) n.silent = false;
  m.set(key, n);
}
export function parsePorts(s: string): number[] {
  const out = new Set<number>();
  for (const p of s.split(/[\s,;]+/).filter(Boolean)) { const n = Number(p); if (!/^\d+$/.test(p) || n < 1 || n > 65535) throw `porta inválida: ${p}`; out.add(n); }
  if (!out.size || out.size > 32) throw "escolha de 1 a 32 portas, separadas por vírgula";
  return [...out];
}
/** Tabela para o Excel. O nome vem da rede: não pode virar fórmula nem quebrar a linha. */
export const tsv = (rows: string[][]) => [["IP", "Nome", "MAC", "Fabricante", "Modelo", "Portas"], ...rows].map((r) => r.map((c) => c.replace(/\s+/g, " ").replace(/^(?=[=+\-@])/, "'")).join("\t")).join("\r\n");
