# Modelo de ameaças do primeiro servidor LAN

O processo Windows acessa arquivos do usuário. Um dispositivo na mesma rede pode enviar requisições e uma página aberta no navegador pode tentar atingir a rede local. A administração passa pelo Rust local e futuramente pelo IPC. O HTTP usa somente IDs públicos e depende de um cookie emitido pelo pareamento. A rede permanece HTTP, conforme S-203 a S-305.

| Risco | Prioridade | Controlar e testar |
| --- | --- | --- |
| Bind incorreto ou requisição de IP público | Alta | Validar IP antes do bind e usar o endereço real do socket na aceitação. Rejeitar endereços públicos, curingas e de loopback. |
| DNS rebinding ou site de terceiro | Alta | Validar Host contra o IP e porta do bind, recusar autoridade ambígua e limitar a GET. Sem CORS. Cookie SameSite=Strict. |
| Reuso ou adivinhação do pareamento | Alta | Entropia do SO, expiração, comparação em tempo constante, consumo único sob lock, limitação de tentativas e redirecionamento para URL limpa. |
| Acesso por caminho ou redirecionamento do arquivo | Alta | Resol­ver UUID no catálogo, conferir tipo e caminho final no handle e abrir em leitura com proteção contra impersonação. Nunca enviar caminhos. |
| Exaustão por conexões e downloads | Alta | Limitar conexões, requisições e tamanho dos cabeçalhos, impor timeout de cabeçalho e escrita e manter streaming com buffer fixo. |
| Nome hostil em cabeçalho ou HTML | Média | Codificar Content-Disposition e servir como attachment com nosniff. Testar nomes Unicode e controles. A página futura usa textContent. |

O Windows exige uma chamada nativa para consultar o caminho final associado ao handle existente. O wrapper será pequeno, com API segura e testes no Windows. O núcleo e o servidor continuam com `forbid(unsafe_code)`. [GetFinalPathNameByHandle](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew)
