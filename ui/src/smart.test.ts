import { expect, test } from "vitest";
import { parseTarget } from "./api";
import { LIBRARY, detectVendor, fieldsOf, FIELDS, fill, search } from "./library";
import { answerParts, asInfo, cleanPaste, colorize, configText, configuring, mask, paging, refused, samePrompt, screenText, hidden, ipInfo, linuxPrompt, macInfo, pageKey, stripAnsi, tokens } from "./smart";
test("endereços da barra", () => {
  expect(parseTarget("10.0.0.1", "ssh")).toEqual({ address: "10.0.0.1", port: 22 });
  expect(parseTarget("ssh admin@R1.local:2222", "ssh")).toEqual({ address: "r1.local", port: 2222 });
  expect(parseTarget("[2001:db8::1]:2200", "ssh")).toEqual({ address: "2001:db8::1", port: 2200 });
  expect(parseTarget("2001:db8::1", "telnet")).toEqual({ address: "2001:db8::1", port: 23 });
  expect(parseTarget("10.0.0.1:99999", "ssh")).toBeNull();
  expect(parseTarget("a b c", "ssh")).toBeNull();
});
test("cores não mudam o texto", () => {
  const s = "Gi0/1 10.0.0.1 YES up down 00:11:22:33:44:55\r\n";
  expect(stripAnsi(colorize(s))).toBe(s);
  expect(colorize(s)).toContain("\x1b[32mup\x1b[39m");
  expect(colorize("\x1b[31mup")).toBe("\x1b[31mup");
});
test("IP, AS e MAC", async () => {
  expect(ipInfo("100.100.1.1")).toMatch(/CGNAT/); expect(ipInfo("8.8.8.8")).toBe("IP público"); expect(ipInfo("224.0.0.5")).toBe("Multicast"); expect(ipInfo("192.168.1.1")).toMatch(/privado/);
  expect(asInfo(65001)).toBe("AS privado"); expect(asInfo(15169)).toBe("AS público");
  expect(await macInfo("0000.0c12.3456")).toMatch(/cisco/i); expect(await macInfo("02:00:00:00:00:01")).toMatch(/software/);
  expect(tokens("via 10.0.0.1, AS 65001 v1.2.3.4.5 0011.2233.4455").map((t) => t.kind)).toEqual(["ip", "mac", "as"]);
});
test("biblioteca completa e segura", () => {
  for (const e of LIBRARY) for (const c of Object.values(e.cmd)) { for (const f of fieldsOf(c)) expect(FIELDS[f], `${e.title}: ${f}`).toBeTruthy(); expect(c).toMatch(/^(show|display|ping|tracert|traceroute|\/ping|\/tool traceroute|\/[a-z ]+ (print|monitor))\b[^\n;]*$/); }
  expect(fill("ping {ip}", { ip: "1.1.1.1\nreload" })).toBe("ping 1.1.1.1reload");
  expect(search("sinal optica", "ios")[0].title).toBe("Sinal óptico do módulo");
});
test("fabricante pelo prompt", () => {
  for (const [p, v] of [["R1#", "ios"], ["RP/0/RSP0/CPU0:A9K#", "xr"], ["<NE40>", "vrp"], ["[~NE40-ae1]", "vrp"], ["[admin@MikroTik] >", "ros"], ["lab@vmx>", "junos"], ["* X670.1 #", "exos"], ["MA5800-X7(config)#", "olt"]]) expect(detectVendor(p, ""), p).toBe(v);
  expect(detectVendor("user@srv:~$", "")).toBeNull();
});
test("colar", () => { expect(hidden("show\u200b ver")).toBe(1); expect(cleanPaste("a\u200b\r\nb\u00a0c")).toBe("a\nb c"); });

test("backup: o texto que ficou na tela", () => {
  // MikroTik: redesenha o comando e o prompt
  const ros = "\r[admin@RB] > /exp\r[admin@RB] > /export\r\n# jan/01/2026 by RouterOS 7\r\n/ip address\r\nadd address=192.0.2.1/24 \\\r\n    interface=ether1\r\n\r\r\r\r[admin@RB] >                    \r\x1b[K[admin@RB] > \x1b[K";
  expect(configText(ros, "/export", "[admin@RB] >")).toBe("# jan/01/2026 by RouterOS 7\n/ip address\nadd address=192.0.2.1/24 \\\n    interface=ether1");
  expect(screenText(ros).at(-1)).toBe("[admin@RB] >");
  // páginas apagadas com retorno, com backspace ou com cursor
  const more = "--More--, next page: Space, continue: c, quit: ESC";
  for (const wipe of ["\r" + " ".repeat(60) + "\r", "\b".repeat(60) + " ".repeat(60) + "\b".repeat(60), "\x1b[60D" + " ".repeat(60) + "\x1b[60D", "\r\x1b[K", "\r\n"]) {
    expect(paging("hostname SW1\r\n" + more)).toBe(true);
    expect(configText("show running-config\r\nhostname SW1\r\n!\r\n" + more + wipe + "vlan 10\r\nSW1#", "show running-config", "SW1#")).toBe("hostname SW1\n!\nvlan 10");
  }
  expect(paging("---- More ----")).toBe(true); expect(paging("Press any key to continue (Q to quit)")).toBe(true); expect(paging("description more users")).toBe(false); expect(paging("SW1#")).toBe(false);
  expect(detectVendor("DM2500#", "")).toBe("ios"); expect(detectVendor("[admin@Switch da sala - 01] >", "")).toBe("ros");
});
test("prompt do modo de configuração", () => {
  for (const l of ["R1(config)#", "R1#", "R1(config)# ", "R1*(config)#"]) expect(samePrompt(l, "R1#")).toBe(true);
  expect(samePrompt("ana@R1#", "ana@R1>")).toBe(true);
  for (const l of ["R2(config)#", "hostname R1", "", "#", "R1(config)", "% Invalid input: R1#"]) expect(samePrompt(l, "R1#")).toBe(false);
  expect(configuring("R1(config)#")).toBe(true); expect(configuring("R1#")).toBe(false);
  expect(refused("% Invalid input detected")).toBe(true); expect(refused("a\nb\nc\nd")).toBe(false);
});
test("nenhuma senha sai do computador", () => {
  const S = "S3gr3d0xyz";
  for (const l of [`username ana privilege 15 secret 5 ${S}`, `enable password ${S}`, `snmp-server community ${S} RO`, `snmp-agent community read cipher ${S}`, `set snmp community ${S} authorization read-only`, `/user add name=ana password=${S} group=full`, `/ppp secret add name=ana password="${S} b" service=pppoe`,
    `set wpa2-pre-shared-key=${S} mode=x`, `encrypted-password "$6$${S}"; ## SECRET-DATA`, `ip ospf message-digest-key 1 md5 ${S}`, `neighbor 192.0.2.1 password 7 ${S}`, `tacacs-server key ${S}`, `crypto isakmp key ${S} address 0.0.0.0`, ` key-string 7 ${S}`, `radius-server host 192.0.2.1 key ${S}`, `local-user ana password irreversible-cipher ${S}`,
    `<password>${S}</password>`, `"password": "${S}"`, `senha: ${S}`, `Password: ${S}`, `copy ftp://ana:${S}@192.0.2.1/x`, `root:$1$ab$${S}:0`, `x %^%#${S} z%^%# y`, `wireguard private-key="${S}"`, `password=\\\n    ${S}`, `-----BEGIN RSA PRIVATE KEY-----\n${S}\n-----END RSA PRIVATE KEY-----`, `-----BEGIN RSA PRIVATE KEY-----\n${S}`, `password "${S}`, `community-name ${S}`, `api_key=${S}`, `community=${S},outra`])
    { const m = mask(l); expect(m.text, l).not.toContain(S); expect(m.hid, l).toBeGreaterThan(0); }
  const ok = "interface Gi0/1\n description Cliente\n ip address 192.0.2.1 255.255.255.0\n service password-encryption\nrouter bgp 65000";
  expect(mask(ok)).toEqual({ text: ok, hid: 0 });
});
test("resposta com comandos", () => {
  expect(answerParts("Veja **isto**:\n```\nshow ip\n```\nDepois:\n```cisco\nconf t\n vlan 10\n```")).toEqual([{ code: false, text: "Veja isto:" }, { code: true, text: "show ip" }, { code: false, text: "Depois:" }, { code: true, text: "conf t\n vlan 10" }]);
  expect(answerParts("só `texto`")).toEqual([{ code: false, text: "só texto" }]);
});
test("roteador Datacom com prompt de Linux", () => {
  expect(samePrompt("SEDE_01#", "SEDE_01:~$")).toBe(true); expect(samePrompt("ana@SEDE#", "ana@SEDE:/config$")).toBe(true); expect(samePrompt("OUTRO#", "SEDE_01:~$")).toBe(false);
  expect(linuxPrompt("SEDE_01:~$")).toBe(true); expect(linuxPrompt("SEDE_01#")).toBe(false); expect(linuxPrompt("SW1>")).toBe(false);
  expect(refused("  Configuration path: [running-config] is not valid\n  Show failed\n\n[edit]")).toBe(true); expect(refused("  Invalid command: [terminal]")).toBe(true);
  const raw = "run show configuration all\r\n interfaces {\r\n     ethernet eth1 {\r\n:\r\x1b[K         address 192.0.2.1/24\r\n     }\r\n }\r\n\x1b[7m(END)\x1b[27m\r\x1b[K[edit]\r\nSEDE_01# ";
  expect(configText(raw, "run show configuration all", "SEDE_01#")).toBe(" interfaces {\n     ethernet eth1 {\n         address 192.0.2.1/24\n     }\n }");
  expect(paging("     }\r\n:")).toBe(true); expect(pageKey("     }\r\n:")).toBe(" "); expect(pageKey("x\r\n\x1b[7m(END)\x1b[27m")).toBe("q"); expect(paging("description a:")).toBe(false);
});
