# Segurança

## Onde cada coisa fica

| O quê | Onde | Proteção |
|---|---|---|
| Senhas, senhas de chave e senha do enable | Gerenciador de Credenciais do Windows | Do próprio Windows, por usuário |
| Hosts, pastas, nomes de usuário e chaves de servidor conhecidas | `%LOCALAPPDATA%\br.omniterm.app\omniterm.db` | Sem criptografia, e sem senhas |
| Histórico das sessões | `%LOCALAPPDATA%\br.omniterm.app\historico` | Criptografado. A chave fica no Gerenciador de Credenciais |
| Configuração dos servidores | `%LOCALAPPDATA%\br.omniterm.app\servidores.json` | Sem criptografia, e sem senhas |
| Senhas e chave dos servidores | Gerenciador de Credenciais do Windows | Do próprio Windows, por usuário |
| Backups de configuração | `Documentos\OmniTerm\Backups` | Criptografados. A chave fica no Gerenciador de Credenciais. Os antigos, em `.txt`, ficam em texto até você converter |
| Chaves do Claude e do Gemini | Gerenciador de Credenciais do Windows | Do próprio Windows, por usuário |
| Arquivos exportados | Pasta Downloads | Criptografados com a senha que você escolher |

Os arquivos exportados usam Argon2id para derivar a chave e XChaCha20-Poly1305 para criptografar. A senha precisa de pelo menos 12 caracteres. Sem ela não há como recuperar o conteúdo.

## Cuidados do programa

- A chave de cada servidor SSH é guardada na primeira conexão. Se mudar, a conexão é bloqueada.
- Algoritmos fracos ficam desligados e só são aceitos no host em que você permitir.
- O login automático por Telnet depende de uma liberação em cada login salvo.
- Senhas salvas digitadas pelo menu vão direto para a conexão, sem passar pela tela do programa.
- Os [servidores](servidores.md) só ligam quando você clica. Quem acessa não sai da pasta escolhida em FTP, TFTP, HTTP e SFTP. Depois de 5 senhas erradas, o IP fica bloqueado por 5 minutos.
- O programa não tem telemetria nem servidor próprio. Os testes de rede e as conexões saem direto do seu computador.
- Os sites do Claude e do Gemini abrem dentro da janela sem acesso às funções nem aos dados do programa.
- Com chave, só vai para o Claude ou o Gemini o que você escreve ou anexa. Senhas reconhecidas no texto são escondidas, mas confira antes de enviar.

## Atualização

- O programa só consulta o GitHub quando você clica em **Verificar atualização**, ou em **Baixar e instalar**.
- O download usa HTTPS, e o arquivo só é instalado se o tamanho e o SHA-256 forem os publicados no repositório.
- A versão publicada tem uma assinatura digital (Ed25519). Sem a chave de quem publica, ninguém faz o programa aceitar outra versão, mesmo que consiga gravar no repositório. Ainda assim, use verificação em duas etapas na sua conta do GitHub.
- Essa assinatura vale para o botão de atualização. O instalador baixado à mão não tem certificado do Windows: confira o SHA-256.
- O código de acesso fica no Cofre do Windows e só é enviado ao GitHub. Crie com permissão apenas de leitura e só para este repositório.

## O que depende de você

- SSH e Telnet ligados dão acesso ao seu usuário do Windows a quem tiver a senha. Use uma senha forte e desligue ao terminar. Telnet, FTP e HTTP não têm criptografia, e TFTP não tem senha.
- Backups salvos em texto costumam conter senhas e comunidades SNMP. Apague depois de usar e não envie para este repositório.
- Guarde fora do computador uma cópia da chave dos backups. Sem ela, eles não abrem em outro Windows.
- A criptografia dos backups protege o arquivo copiado ou roubado. Quem entra no seu usuário do Windows consegue abrir pelo programa.
- Se uma senha aparecer na tela com o histórico ligado, ela também fica no histórico.
- Desinstalar o programa não apaga os dados. Para apagar tudo, remova a pasta `%LOCALAPPDATA%\br.omniterm.app` e as entradas `OmniTerm` no Gerenciador de Credenciais.
