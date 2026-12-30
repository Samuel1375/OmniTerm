# Desenvolvimento

O programa usa Rust e [Tauri 2](https://tauri.app) na parte nativa, e React com [xterm.js](https://xtermjs.org) na interface.

## Organização

| Pasta | Conteúdo |
|---|---|
| `core/` | Conexões, ferramentas de rede, banco e criptografia. Não depende da interface |
| `core/src/net/` | Terminal de rede: `icmp.rs` envia os pacotes, `tools.rs` tem os comandos, `mod.rs` tem a linha de comando |
| `core/src/ssh.rs`, `telnet.rs`, `serial.rs`, `local.rs` | Um arquivo por tipo de conexão |
| `core/src/net/scan.rs` | Busca de equipamentos: ping, ARP, portas e MNDP |
| `core/src/servers/` | Servidores FTP, TFTP, HTTP, SSH/SFTP e Telnet. Testes em `core/tests/servidores.rs` |
| `core/src/session.rs` | Tipos comuns: o que entra e o que sai de uma sessão |
| `core/src/update.rs` | Consulta a versão nova no GitHub, confere a assinatura e baixa |
| `core/src/backup.rs` | Criptografia dos backups |
| `core/src/claude.rs`, `assistant.rs` | Conversa com chave: Claude e Gemini |
| `core/src/net/speed.rs` | Velocidade entre dois pontos, com o protocolo do iperf3 |
| `core/src/watch.rs` | Lê o prompt: nome do equipamento, login do Telnet e enable |
| `src-tauri/` | Janela e comandos chamados pela interface |
| `ui/` | Interface |
| `ui/src/library.ts` | Comandos prontos e comandos de backup de cada fabricante |
| `instalador/` | Script do instalador (NSIS) |

Cada sessão recebe `Input` (teclas, tamanho da janela, respostas) e devolve `Event` (texto do terminal ou mudança de estado). Para criar um tipo novo de conexão, siga esse formato e acrescente a opção em `Open`, no `src-tauri/src/main.rs`.

No Windows, o ping usa a API `IcmpSendEcho`, que não pede administrador. Na serial, uma única thread lê e escreve, porque no Windows as duas operações na mesma porta esperam uma pela outra.

## Compilar no Windows

É preciso ter Node.js, Rust (`x86_64-pc-windows-msvc`), o Build Tools do Visual Studio com a carga de trabalho C++ e, para o instalador, o [NSIS](https://nsis.sourceforge.io). Na pasta do projeto, no PowerShell:

    cd ui; npm.cmd ci; npm.cmd run build; cd ..
    cargo build --release -p omniterm --features tauri/custom-protocol
    cd instalador; & "${env:ProgramFiles(x86)}\NSIS\makensis.exe" -INPUTCHARSET UTF8 omniterm.nsi; cd ..

O programa sai em `target/release/omniterm.exe` e o instalador em `instalador/OmniTerm-Instalador.exe`.

## Publicar uma versão

1. Mude o número em `core/Cargo.toml`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `ui/package.json` e `instalador/omniterm.nsi`.
2. Descreva a versão no `CHANGELOG.md` e compile como acima.
3. Rode `python instalador/publicar.py`. Ele prepara a pasta `downloads/` e assina a versão.
4. Envie para a branch `main`. O botão de atualização lê `downloads/versao.json` de lá, então a versão nova aparece assim que a pasta é enviada.

### Chave de assinatura

A chave particular fica no Cofre do Windows de quem publica, e a pública em `core/src/update.rs`. Guarde uma cópia fora do computador:

    cargo run -p omniterm-core --example assinar -- copia D:/chave-omniterm.bin
    cargo run -p omniterm-core --example assinar -- restaurar D:/chave-omniterm.bin

Quem perde a chave precisa criar outra, trocar a pública e pedir que todos instalem a próxima versão à mão. Nunca envie a chave para o repositório.

## Testar

    cargo test -p omniterm-core
    cd ui && npx vitest run

Os testes de SSH contra um servidor só rodam com `OMNITERM_SSHD=porta,usuário,senha,chave`, apontando para um sshd local. Sem essa variável, eles passam sem testar nada. O teste de ping precisa de permissão para ICMP no Linux.

Dois exemplos ajudam a testar sem abrir a janela:

    cargo run -p omniterm-core --example rede -- ping 8.8.8.8
    cargo run -p omniterm-core --example serial -- COM3 9600 "show version"

A variável `OMNITERM_DADOS` aponta para outra pasta de dados, para não mexer nos dados reais durante os testes.

## Nomes internos

O OmniTerm usa nomes próprios, para não misturar dados com o TFT SSH Client:

- o identificador e a pasta `br.omniterm.app`, e o banco `omniterm.db`;
- o serviço `OmniTerm` no Gerenciador de Credenciais;
- os pacotes `omniterm` e `omniterm-core`.

Só o começo dos arquivos exportados (`SONDA1`, em `core/src/crypt.rs`) continua igual ao do programa original, para que os arquivos exportados por ele possam ser importados.
