import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

/** Um ponto; `null` é falha: quebra a linha e ganha uma marca embaixo. */
export interface Point { v: number | null; tip: string }
/** Topo redondo da escala: 1, 2 ou 5 vezes uma potência de 10. */
export const nice = (n: number) => { const p = 10 ** Math.floor(Math.log10(Math.max(n, 1e-9))); return [1, 2, 5, 10].map((k) => k * p).find((x) => x >= n)!; };
export function Chart({ data, slots, height, axis, label, min = 1 }: { data: Point[]; slots: number; height: number; axis?: (v: number) => ReactNode; label: string; min?: number }) {
  const box = useRef<HTMLDivElement>(null); const [w, setW] = useState(0); const [at, setAt] = useState<number | null>(null);
  useLayoutEffect(() => { const r = new ResizeObserver(() => setW(box.current?.clientWidth ?? 0)); r.observe(box.current!); return () => r.disconnect(); }, []);
  const d = data.slice(-slots); const top = nice(Math.max(min, ...d.map((p) => p.v ?? 0))); const left = axis ? 62 : 0; const step = (w - left - 6) / Math.max(1, slots - 1);
  // o mais novo fica à direita
  const x = (i: number) => w - 5 - (d.length - 1 - i) * step; const y = (v: number) => height - 8 - (v / top) * (height - 16);
  const runs: number[][] = []; d.forEach((p, i) => { if (p.v === null) return; const r = runs.at(-1); if (r && r.at(-1) === i - 1) r.push(i); else runs.push([i]); });
  const move = (e: React.PointerEvent) => { const r = box.current!.getBoundingClientRect(); const i = Math.round(d.length - 1 - (w - 5 - (e.clientX - r.left)) / step); setAt(d.length ? Math.max(0, Math.min(d.length - 1, i)) : null); };
  const p = at !== null ? d[at] : undefined;
  return <div className="chart" ref={box} style={{ height }} onPointerMove={move} onPointerLeave={() => setAt(null)}>
    {w > 0 && <svg width={w} height={height} role="img" aria-label={label}>
      {axis && [0, 0.5, 1].map((k) => <g key={k}><line className="gridline" x1={left} x2={w} y1={y(top * k)} y2={y(top * k)} /><text x={left - 8} y={y(top * k) + 4} textAnchor="end">{axis(top * k)}</text></g>)}
      {runs.map((r) => r.length > 1 ? <polyline key={r[0]} className="line" points={r.map((i) => `${x(i)},${y(d[i].v!)}`).join(" ")} /> : <circle key={r[0]} className="spot" cx={x(r[0])} cy={y(d[r[0]].v!)} r={2} />)}
      {d.map((q, i) => q.v === null && <line key={i} className="miss" x1={x(i)} x2={x(i)} y1={height - 8} y2={height - 8 - Math.min(14, height / 2)} />)}
      {p && <><line className="cross" x1={x(at!)} x2={x(at!)} y1={4} y2={height - 4} />{p.v !== null && <circle className="spot ring" cx={x(at!)} cy={y(p.v)} r={4} />}</>}
    </svg>}
    {p && <div className="charttip" style={x(at!) > w / 2 ? { right: w - x(at!) + 10 } : { left: x(at!) + 10 }}>{p.tip}</div>}
  </div>;
}
