# HTTPS opcional na LAN

- Importar a cadeia do servidor e a chave privada PEM por IPC e guardar uma cópia protegida com DPAPI.
- Validar a correspondência entre o certificado, a chave e o IP anunciado. Aplicar TLS antes do HTTP, sem fallback ao texto claro.
- Migrar a lista de pareamentos de forma atômica. Manter credenciais em reinícios no mesmo protocolo e revogar ao mudar de protocolo.
- Emitir cookies Secure em HTTPS e manter autenticação, limites da LAN e retomada de download.

| Fronteira | Controle |
| --- | --- |
| Navegador na LAN | O navegador valida a cadeia e o SAN do IP. O servidor mantém os limites por IP, exige Host correspondente e encerra handshakes lentos. |
| HTTP antigo e HTTPS | Nome de cookie próprio e registro persistente marcado por protocolo. A troca invalida registros anteriores antes de admitir requisições. |
| Perfil Windows | Importação local com leitura limitada. O arquivo persistido é selado pela DPAPI e a chave fica fora da API e dos logs. |
| Troca de rede ou configuração ilegível | Falhar se o certificado não serve para o novo IP ou não pode ser aberto. O modo escrito no perfil continua selecionado até ação explícita do usuário. |
