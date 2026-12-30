# OmniTerm

![OmniTerm](docs/imagens/logo.png)

Programa para Windows que junta, na mesma janela, o acesso a equipamentos de rede (SSH, Telnet e porta serial) e as ferramentas de diagnóstico do dia a dia: ping, tracert, MTR, teste de porta, DNS e monitor. Não é preciso abrir o cmd.

O OmniTerm é baseado no [TFT SSH Client](https://github.com/llk2420/tft-ssh-client), de llk2420, sob a licença MIT.

## Ferramentas integradas

| Ferramenta | Para que serve | Como abrir |
|---|---|---|
| **Ping** | Ver se um host responde, com tempo e perda | Ferramentas, Ping, ou `ping 8.8.8.8 -t` |
| **Tracert** | Ver o caminho até o destino, salto por salto | Ferramentas, Tracert, ou `tracert 8.8.8.8` |
| **MTR** | Acompanhar perda e latência de cada salto ao vivo | Ferramentas, MTR, ou `mtr 8.8.8.8` |
| **Porta** | Testar portas TCP em IP público ou de LAN | Ferramentas, Testar porta, ou `porta 10.0.0.1 22,80,443` |
| **DNS** | Resolver um nome, ou achar o nome de um IP | `dns exemplo.com` |
| **IP** | Listar os endereços deste computador | `ip` |
| **SSH e Telnet** | Acessar roteadores, switches, OLTs e servidores | Barra de cima, ou duplo clique em um host |
| **Serial (COM)** | Acessar o console pelo cabo, com backup e Break | Ferramentas, Porta serial |
| **Terminal local** | PowerShell, Prompt de comando e WSL em abas | Botão + Terminal |
| **Descobrir** | Procurar equipamentos na rede: IP, MAC, fabricante, portas e MikroTik | Botão Descobrir |
| **Servidores** | Oferecer uma pasta por FTP, TFTP, HTTP ou SFTP, e o terminal por SSH ou Telnet | Botão Servidores |
| **Comandos prontos** | Biblioteca com 34 consultas, para 7 sistemas de equipamento | Botão Comandos |
| **Monitor** | Acompanhar vários equipamentos ao vivo, com gráfico de resposta | Ferramentas, Monitor |
| **Sub-rede** | Calcular máscara, faixa e divisão de redes | Ferramentas, Calculadora de sub-rede |
| **Velocidade** | Medir a rede entre dois computadores, compatível com o iperf3 | Ferramentas, Velocidade entre dois pontos |
| **Claude e Gemini** | Tirar dúvidas ao lado do terminal, pelo site ou com a sua chave | Botões Claude e Gemini |
| **Atualização** | Baixar e instalar a versão nova do programa | Configurações, aba Atualização |
| **Backup** | Salvar a configuração do equipamento, criptografada, e comparar versões | Ferramentas, ou botão direito na aba |

O ping, o tracert e o MTR são do próprio programa: não chamam o `ping.exe` nem pedem administrador.

## Instalar

**[Baixar o OmniTerm portátil](https://github.com/Samuel1375/OmniTerm/raw/main/downloads/OmniTerm-portatil.zip)**, para Windows 10 e 11 de 64 bits.

1. Extraia o zip em uma pasta sua, como Documentos.
2. Abra o `omniterm.exe`. Não precisa instalar nem de administrador.

Para atualizar, use **Configurações > Atualização**: o zip novo vai para a pasta Downloads, e você troca a pasta. Hosts e senhas continuam salvos.

> **Sobre o instalador:** o Windows Defender está bloqueando o `OmniTerm-Instalador.exe` da versão 0.6.0 como `Trojan:Win32/Ulthar.A!ml`. Tudo indica um alarme falso: o mesmo Defender não encontrou ameaça no programa nem no zip portátil. Enquanto isso não se resolve, use o portátil. Não desative o antivírus.

O programa não tem certificado pago, então o Windows pode mostrar um aviso na primeira vez. Clique em **Mais informações** e depois em **Executar assim mesmo**. Os códigos para conferir os arquivos estão em `downloads/SHA256SUMS.txt`.

O OmniTerm usa pasta de dados e cofre próprios, separados do TFT SSH Client. Os dois podem ficar no mesmo computador. Para trazer hosts e logins de lá, exporte no TFT SSH Client e importe aqui. Veja no [guia de uso](docs/guia-de-uso.md#importar-e-exportar).

## Documentação

- [Ferramentas de rede](docs/ferramentas-de-rede.md): todos os comandos, opções e como ler os resultados
- [Conexões](docs/conexoes.md): SSH, Telnet, porta serial e terminal local
- [Servidores](docs/servidores.md): FTP, TFTP, HTTP, SSH/SFTP e Telnet neste computador
- [Guia de uso](docs/guia-de-uso.md): hosts, logins, comandos prontos, backup, assistentes, histórico, importação e atalhos
- [Segurança](docs/seguranca.md): onde ficam as senhas e o que é criptografado
- [Desenvolvimento](docs/desenvolvimento.md): organização do código, compilação e testes
- [Mudanças](CHANGELOG.md): o que entrou em cada versão

## O que ainda não faz

- Navegar pelos arquivos de um servidor SFTP remoto, túneis e agente de chaves SSH.
- Atualização sem clique: o programa só procura versão nova quando você pede.
- Histórico e lista de hosts para conexões seriais.
- Teste de velocidade da internet: só mede entre dois computadores seus.

## Situação dos testes

A versão 0.6.0 foi compilada no Windows 10 e os testes automáticos passaram. O backup foi conferido em equipamento Datacom real.

Ainda não foram testados: as conversas com chave do Claude e do Gemini usando contas reais, e a porta serial física. Os testes de SSH contra um OpenSSH dependem de um sshd configurado e ficam de fora.

## Licença

O código usa a [licença MIT](LICENSE): você pode usar, mudar e distribuir, desde que mantenha o aviso de licença. As bibliotecas usadas têm licenças próprias, listadas em [LICENCAS.txt](LICENCAS.txt). A lista de fabricantes por MAC tem licença própria, em [ui/src/oui.LICENSE.txt](ui/src/oui.LICENSE.txt).
