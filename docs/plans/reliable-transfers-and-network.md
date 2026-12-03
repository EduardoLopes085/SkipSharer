# Retomada de downloads e recuperação da rede

- Validar a retomada com um intervalo por requisição no fluxo HTTP real. O envio comum e o secreto compartilham a leitura dos cabeçalhos e preservam suas autorizações.
- Salvar o modo de rede e a porta no perfil local. Reavaliar a interface apenas enquanto o modo automático estiver ativo e informar o endereço realmente usado.
- Preservar dados ilegíveis para diagnóstico. Um registro de pareamento inválido deve negar credenciais antigas sem bloquear o acesso local à biblioteca.

| Fronteira | Controle |
| --- | --- |
| Cabeçalhos recebidos da LAN | Autorizar antes de abrir o arquivo, validar um único intervalo sem overflow e manter o streaming limitado pelo comprimento da resposta. |
| Retomada após alteração do arquivo | Usar identificador de versão do mesmo handle e enviar o arquivo completo quando o `If-Range` divergir. O envio secreto ainda exige prefixo já enviado. |
| Reconexão após troca de endereço | Fazer bind somente em endereço privado. Encerrar a instância anterior antes de escutar em outro endereço e descartar convites pendentes. |
| Configuração e credenciais no Windows | Gravar atomicamente, validar os dados antes de usá-los e preservar a revogação. Nunca recuperar credenciais de um registro inválido. |
