import { expect, test } from "vitest";
import { addFound, parsePorts, tsv, type Found, type Row } from "./found";
const f = (p: Partial<Found>): Found => ({ ip: null, mac: null, name: null, ms: null, ports: null, identity: null, board: null, version: null, interface: null, about: null, own: false, gateway: false, silent: false, ...p });
test("junta as partes do mesmo equipamento", () => {
  const m = new Map<string, Row>();
  addFound(m, f({ mac: "AA", identity: "Torre" }));
  addFound(m, f({ ip: "10.0.0.1", mac: "AA", ms: 2, gateway: true }));
  addFound(m, f({ ip: "10.0.0.1", ports: [22], name: "torre.lan", gateway: true }));
  addFound(m, f({ mac: "AA", board: "RB750" }));
  expect([...m.values()]).toEqual([f({ ip: "10.0.0.1", mac: "AA", ms: 2, ports: [22], name: "torre.lan", identity: "Torre", board: "RB750", gateway: true })]);
  // dois IPs no mesmo MAC continuam sendo duas linhas
  addFound(m, f({ ip: "10.0.0.2", mac: "AA", silent: true }));
  expect(m.size).toBe(2);
});
test("portas e cópia para o Excel", () => {
  expect(parsePorts("22, 80;22")).toEqual([22, 80]);
  for (const x of ["", "0", "70000", "ssh", "1-5"]) expect(() => parsePorts(x)).toThrow();
  expect(tsv([["10.0.0.1", "=cmd\t|x\n", "", "", "", ""]]).split("\r\n")[1]).toBe("10.0.0.1\t'=cmd |x \t\t\t\t");
});
