import { useEffect, useRef } from "react";
import { call } from "./api";
import { msg, useEnv } from "./ui";

export type Who = "claude" | "gemini";
// um pedido de cada vez: esconder não pode passar na frente de mostrar
let line: Promise<unknown> = Promise.resolve();
const next = (f: () => Promise<unknown>) => { line = line.then(f, f); return line; };

/** Reserva o lugar do site. Ele é desenhado pelo Windows por cima da página, então some quando há menu ou caixa aberta. */
export function SitePane({ who, on }: { who: Who; on: boolean }) {
  const { toast } = useEnv(); const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!on) return;
    const el = box.current!; let frame = 0, last = "";
    const place = () => { frame = 0; const r = el.getBoundingClientRect(); const now = `${r.x} ${r.y} ${r.width} ${r.height}`; if (!r.width || now === last) return; last = now; next(() => call("site_show", { who, x: r.x, y: r.y, width: r.width, height: r.height })).catch((x) => toast(msg(x), true)); };
    const soon = () => { frame ||= requestAnimationFrame(place); };
    const ro = new ResizeObserver(soon); ro.observe(el); addEventListener("resize", soon); place();
    return () => { ro.disconnect(); removeEventListener("resize", soon); cancelAnimationFrame(frame); next(() => call("site_hide")).catch(() => {}); };
  }, [who, on]);
  return <div className="site" ref={box}><p className="hint">{on ? "Abrindo o site…" : "O site volta quando você fechar a caixa ou o menu aberto."}</p></div>;
}
