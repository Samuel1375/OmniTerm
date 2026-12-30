import { expect, test } from "vitest";
import { compare, deviceOf, hunks } from "./compare";
import { addFound, type Found } from "./found";
import { add, down, parseWatch, stats, type Track } from "./monitor";
import { facts, fit, inside, parseIp, parseNet, show, split } from "./subnet";

test("sub-rede IPv4", () => {
  const f = facts(parseNet("192.0.2.77/26")!);
  expect([f.network, f.mask, f.wildcard, f.broadcast, f.from, f.to, f.usable]).toEqual(["192.0.2.64/26", "255.255.255.192", "0.0.0.63", "192.0.2.127", "192.0.2.65", "192.0.2.126", 62n]);
  expect(parseNet("10.1.2.3 255.255.252.0")!.prefix).toBe(22); expect(parseNet("10.1.2.3 0.0.3.255")!.prefix).toBe(22); expect(parseNet("10.1.2.3")!.prefix).toBe(24);
  expect(facts(parseNet("0.0.0.0/0")!).usable).toBe(4294967294n);
  const p = facts(parseNet("10.0.0.0/31")!); expect([p.broadcast, p.from, p.to, p.usable]).toEqual([null, "10.0.0.0", "10.0.0.1", 2n]);
  for (const bad of ["", "10.0.0", "10.0.0.256/24", "10.0.0.1/33", "10.0.0.1 255.0.255.0", "10.0.0.1/24 x", "a/24"]) expect(parseNet(bad)).toBeNull();
  expect(facts(parseNet("100.64.1.1")!).kind).toContain("CGNAT"); expect(facts(parseNet("8.8.8.8")!).kind).toBe("Público");
});
test("sub-rede IPv6", () => {
  for (const [a, b] of [["2001:0DB8:0:0:1:0:0:1", "2001:db8::1:0:0:1"], ["::", "::"], ["::1", "::1"], ["fe80::", "fe80::"], ["1:0:2:3:4:5:6:7", "1:0:2:3:4:5:6:7"], ["::ffff:192.0.2.1", "::ffff:c000:201"]]) expect(show(6, parseIp(a)!.ip)).toBe(b);
  for (const bad of ["1::2::3", "1:2:3", ":::", "12345::", "1:2:3:4:5:6:7:8:9"]) expect(parseIp(bad)).toBeNull();
  const f = facts(parseNet("2001:db8:0:5::9/64")!); expect([f.network, f.to, f.broadcast]).toEqual(["2001:db8:0:5::/64", "2001:db8:0:5:ffff:ffff:ffff:ffff", null]);
});
test("dividir rede", () => {
  const s = split(parseNet("10.0.0.0/24")!, 26)!; expect([s.total, s.list.map((x) => x.network)]).toEqual([4n, ["10.0.0.0/26", "10.0.0.64/26", "10.0.0.128/26", "10.0.0.192/26"]]);
  const big = split(parseNet("2001:db8::/32")!, 64)!; expect([big.total, big.list.length]).toEqual([4294967296n, 256]); expect(split(parseNet("10.0.0.0/24")!, 23)).toBeNull();
  expect([fit(1), fit(2), fit(3), fit(254), fit(255)]).toEqual([30, 30, 29, 24, 23]); expect(inside(parseNet("10.0.0.0/23")!, "10.0.1.255")).toBe(true); expect(inside(parseNet("10.0.0.0/23")!, "10.0.2.0")).toBe(false);
});

const rebuild = (l: ReturnType<typeof compare>, k: "add" | "del") => l.filter((x) => x.kind === "same" || x.kind === k).map((x) => x.text).join("\n");
test("comparar backups", () => {
  const a = "# 2026-01-01 08:00 by RouterOS 7\n/ip address\nadd address=192.0.2.1/24\n/ip route\nadd gateway=192.0.2.254\nfim", b = "# 2026-02-01 09:00 by RouterOS 7\r\n/ip address\r\nadd address=192.0.2.2/24\r\n/ip route\r\nadd gateway=192.0.2.254\r\nadd dst=0\r\nfim\r\n";
  const d = compare(a, b); expect(d.filter((x) => x.kind !== "same").map((x) => [x.kind, x.text, x.a ?? x.b])).toEqual([["del", "add address=192.0.2.1/24", 3], ["add", "add address=192.0.2.2/24", 3], ["add", "add dst=0", 6]]);
  expect(compare(a, b, false).filter((x) => x.kind !== "same").length).toBe(5); expect(compare(a, a).every((x) => x.kind === "same")).toBe(true);
  expect(hunks(compare("1\n2\n3\n4\n5\n6\n7\n8", "1\n2\n3\n4\n5\n6\n7\nx"), 1)).toHaveLength(4);
  expect(deviceOf("Switch da sala 2026-01-31 08h00 (2).txt")).toBe("Switch da sala");
});
test("comparação sempre reconstrói os dois arquivos", () => {
  let seed = 7; const r = (n: number) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
  for (let i = 0; i < 400; i++) { const t = () => Array.from({ length: 1 + r(14) }, () => "abcd"[r(4)]).join("\n"); const a = t(), b = t(), d = compare(a, b); expect(rebuild(d, "del")).toBe(a); expect(rebuild(d, "add")).toBe(b); }
  const big = Array.from({ length: 30000 }, (_, i) => `linha ${i}`), other = big.filter((_, i) => i % 40); const t = Date.now(); expect(compare(big.join("\n"), other.join("\n")).filter((x) => x.kind === "del")).toHaveLength(750); expect(Date.now() - t).toBeLessThan(4000);
  const x = compare(Array.from({ length: 5000 }, (_, i) => `a${i}`).join("\n"), Array.from({ length: 5000 }, (_, i) => `b${i}`).join("\n")); expect(x).toHaveLength(10000);
});

test("monitor: uma perda solta não é queda", () => {
  let t: Track = { samples: [], since: 0, up: null }; const ok = { up: true, ms: 10, error: null }, no = { up: false, ms: null, error: null }; const seen: (string | null)[] = [];
  [ok, no, ok, no, no, no, { ...ok, ms: 30 }].forEach((s, i) => { const r = add(t, s, i); t = r.track; seen.push(r.event); });
  expect(seen).toEqual([null, null, null, null, "down", null, "up"]);
  expect(stats(t)).toEqual({ last: 30, avg: 50 / 3, max: 30, loss: (4 / 7) * 100 }); expect(down(t)).toBe(false);
  let d: Track = { samples: [], since: 0, up: null }; for (let i = 0; i < 3; i++) d = add(d, no, i).track; expect(down(d)).toBe(true); expect(stats(d).loss).toBe(100);
});
test("monitor: endereços digitados", () => {
  expect(parseWatch("10.0.0.1")).toEqual({ address: "10.0.0.1", port: null }); expect(parseWatch("site.example:443")).toEqual({ address: "site.example", port: 443 }); expect(parseWatch("2001:db8::1")).toEqual({ address: "2001:db8::1", port: null }); expect(parseWatch("[2001:db8::1]:22")).toEqual({ address: "2001:db8::1", port: 22 });
  for (const bad of ["", "-t", "a b", "10.0.0.1:0", "10.0.0.1:70000", "x;y"]) expect(parseWatch(bad)).toBeNull();
});
test("descobrir: resposta do roteador completa a linha", () => {
  const n: Found = { ip: null, mac: null, name: null, ms: null, ports: null, identity: null, board: null, version: null, interface: null, about: null, own: false, gateway: false, silent: false }; const m = new Map();
  addFound(m, { ...n, ip: "192.0.2.9", ms: 4 }); addFound(m, { ...n, ip: "192.0.2.9", mac: "02:00:00:00:00:01", silent: true }); addFound(m, { ...n, ip: "192.0.2.9", about: "DmSwitch" });
  expect(m.size).toBe(1); expect(m.get("192.0.2.9")).toMatchObject({ ms: 4, mac: "02:00:00:00:00:01", silent: false, about: "DmSwitch" });
});
