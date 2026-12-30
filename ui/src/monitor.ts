export interface Sample { up: boolean; ms: number | null; error: string | null }
export interface Track { samples: (Sample & { at: number })[]; since: number; up: boolean | null }
const KEEP = 600; const FAILS = 2;
/** Cai só depois de duas falhas seguidas: perder um pacote é comum. */
export function add(t: Track, s: Sample, at: number): { track: Track; event: "up" | "down" | null } {
  const samples = [...t.samples.slice(1 - KEEP), { ...s, at }]; const bad = !s.up && samples.length >= FAILS && samples.slice(-FAILS).every((x) => !x.up);
  const up = s.up ? true : bad ? false : t.up; const event = up === t.up || t.up === null ? null : up ? "up" : "down";
  return { track: { samples, up, since: up === t.up ? t.since : at }, event };
}
export const down = (t: Track) => t.up === false;
export function stats(t: Track) {
  const ms = t.samples.flatMap((s) => (s.up && s.ms !== null ? [s.ms] : []));
  return { last: t.samples.at(-1)?.ms ?? null, avg: ms.length ? ms.reduce((a, b) => a + b, 0) / ms.length : null, max: ms.length ? Math.max(...ms) : null, loss: t.samples.length ? (t.samples.filter((s) => !s.up).length / t.samples.length) * 100 : 0 };
}
/** "10.0.0.1" acompanha por ping; "10.0.0.1:443", pela porta. */
export function parseWatch(s: string): { address: string; port: number | null } | null {
  s = s.trim(); const m = /^\[([^\]]+)\](?::(\d+))?$/.exec(s) ?? /^([^:\s]+):(\d+)$/.exec(s); const address = m ? m[1] : s, port = m?.[2] ? Number(m[2]) : null;
  return !/^[\w.\-:%]+$/.test(address) || address.startsWith("-") || (port !== null && (port < 1 || port > 65535)) ? null : { address: address.toLowerCase(), port };
}
export const ms = (n: number | null) => (n === null ? "" : n < 1 ? "<1 ms" : `${n < 10 ? n.toFixed(1).replace(".", ",") : Math.round(n)} ms`);
export const span = (s: number) => (s < 60 ? `${Math.max(0, Math.round(s))} s` : s < 3600 ? `${Math.floor(s / 60)} min` : s < 86400 ? `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min` : `${Math.floor(s / 86400)} d`);
