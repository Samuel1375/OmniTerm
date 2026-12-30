# Servidores

O botão **Servidores** transforma este computador em servidor de arquivos ou de terminal, enquanto o OmniTerm estiver aberto. Escolha o servidor, confira a configuração e clique em **Ligar**. A parte de baixo mostra quem entrou e o que foi baixado ou enviado.

| Servidor | Porta | O que oferece | Entrada |
|---|---|---|---|
| FTP | 21 | Baixar e, se permitido, enviar e apagar arquivos de uma pasta | Usuário e senha, ou aberto |
| TFTP | 69 | Baixar e, se permitido, receber arquivos de uma pasta | Sem senha (o protocolo não tem) |
| HTTP | 80 | Ver uma pasta no navegador e baixar | Aberto, ou usuário e senha |
| SSH / SFTP | 22 | Terminal deste computador e arquivos de uma pasta | Usuário e senha |
| Telnet | 23 | Terminal deste computador | Usuário e senha |

- FTP, TFTP e HTTP usam a pasta `Documentos\OmniTerm\Servidor`, criada na primeira vez. O botão **Escolher…** troca a pasta. O SFTP começa na sua pasta de usuário.
- SSH e Telnet abrem o PowerShell ou o Prompt de comando com o usuário do Windows que está usando o OmniTerm. Se o OmniTerm for aberto como administrador, quem entrar também será administrador.
- O usuário e a senha são só daquele servidor. Não são os do Windows.
- **Escutar em** limita o servidor a uma das redes deste computador.
- Os servidores nunca ligam sozinhos e param quando o OmniTerm é fechado.

## Se não conectar

- **Porta em uso:** outro programa já usa a porta. Feche-o ou escolha outra, como 8080 para HTTP.
- **O computador acessa, mas a rede não:** libere o OmniTerm no Firewall do Windows, só em redes privadas.
- **O FTP entra, mas não lista:** troque o cliente entre modo passivo e ativo.

## Limites

- FTP não tem TLS. HTTP só entrega arquivos.
- O SSH não oferece túneis, login por chave nem comando direto (`ssh pc comando`). A chave do servidor é Ed25519, e equipamentos muito antigos podem não aceitar. Para eles, use FTP ou TFTP.
- Os servidores escutam só em IPv4.
