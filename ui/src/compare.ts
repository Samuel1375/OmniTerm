export type Line = { kind: "same" | "add" | "del"; text: string; a?: number; b?: number };
/** Linha que muda sozinha a cada backup: data de geração, relógio e contadores. */
const VOLATILE = [/^# .*\bby RouterOS\b/i, /^# \w{3}\/\d\d\/\d{4} /, /^! (Last configuration change|NVRAM config last updated|Time:)/i, /^!Time:/i, /^ntp clock-period /i, /^Building configuration/i, /^Current configuration\s*:/i, /^!Software Version .* generated/i];
export const volatile = (l: string) => VOLATILE.some((r) => r.test(l.trim()));
const LIMIT = 3000; // diferenças; acima disso os arquivos não são versões um do outro

/** Myers: o menor número de linhas tiradas e postas. */
function walk(a: string[], b: string[]): ("same" | "add" | "del")[] {
  const n = a.length, m = b.length, max = Math.min(n + m, LIMIT); const trace: Int32Array[] = []; let v = new Int32Array([0, 0, 0]);
  for (let d = 0; d <= max; d++) {
    // v guarda as diagonais de -d-1 a d+1
    const w = new Int32Array(2 * d + 5); let end = false;
    for (let k = -d; k <= d; k += 2) {
      const get = (q: number) => v[q + d] ?? 0;
      let x = d === 0 ? 0 : k === -d || (k !== d && get(k - 1) < get(k + 1)) ? get(k + 1) : get(k - 1) + 1; let y = x - k;
      while (x < n && y < m && a[x] === b[y]) { x++; y++; }
      w[k + d + 1] = x; if (x >= n && y >= m) { end = true; break; }
    }
    trace.push(w);
    if (end) {
      const out: ("same" | "add" | "del")[] = []; let x = n, y = m;
      for (let e = d; e > 0; e--) {
        const p = trace[e - 1], get = (q: number) => p[q + e] ?? 0, k = x - y; const down = k === -e || (k !== e && get(k - 1) < get(k + 1)); const px = get(down ? k + 1 : k - 1), py = px - (down ? k + 1 : k - 1);
        while (x > px && y > py && (down ? x > px && y > py + 1 : x > px + 1 && y > py)) { out.push("same"); x--; y--; }
        out.push(down ? "add" : "del"); x = px; y = py;
      }
      while (x > 0) { out.push("same"); x--; }
      return out.reverse();
    }
    v = w;
  }
  return [...a.map(() => "del" as const), ...b.map(() => "add" as const)];
}
export function compare(before: string, after: string, skip = true): Line[] {
  const cut = (s: string) => s.replace(/^\ufeff/, "").replace(/\r+\n?/g, "\n").replace(/\n+$/, "").split("\n").map((t, i) => ({ t: t.trimEnd(), n: i + 1 })).filter((l) => !skip || !volatile(l.t));
  const a = cut(before), b = cut(after); let s = 0, e = 0;
  while (s < a.length && s < b.length && a[s].t === b[s].t) s++;
  while (e < a.length - s && e < b.length - s && a[a.length - 1 - e].t === b[b.length - 1 - e].t) e++;
  const ops = [...Array<"same">(s).fill("same"), ...walk(a.slice(s, a.length - e).map((l) => l.t), b.slice(s, b.length - e).map((l) => l.t)), ...Array<"same">(e).fill("same")];
  let i = 0, j = 0;
  return ops.map((kind) => (kind === "same" ? { kind, text: b[j].t, a: a[i++].n, b: b[j++].n } : kind === "del" ? { kind, text: a[i].t, a: a[i++].n } : { kind, text: b[j].t, b: b[j++].n }));
}
/** Só as mudanças, com algumas linhas em volta. Número = linhas iguais escondidas. */
export function hunks(l: Line[], around = 3): (Line | number)[] {
  const keep = new Uint8Array(l.length); l.forEach((x, i) => { if (x.kind !== "same") keep.fill(1, Math.max(0, i - around), i + around + 1); });
  const out: (Line | number)[] = []; let gap = 0;
  l.forEach((x, i) => { if (keep[i]) { if (gap) out.push(gap); gap = 0; out.push(x); } else gap++; });
  if (gap) out.push(gap);
  return out;
}
/** Nome do equipamento em "Roteador 2026-01-31 08h00.txt". */
export const deviceOf = (file: string) => file.replace(/\.(txt|omnibkp)$/i, "").replace(/ \(\d+\)$/, "").replace(/ \d{4}-\d\d-\d\d \d\dh\d\d$/, "");
