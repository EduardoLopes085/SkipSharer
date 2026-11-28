# Biblioteca compartilhada e primeiro acesso

- Testar com sessões independentes e conexões simultâneas. Adicionar novos arquivos com o servidor ativo e verificar a pausa por UUID sem afetar o restante da biblioteca.
- Aceitar o PIN de seis dígitos no endereço principal e preservar o link de uso único. Os dois resgatam o mesmo convite e emitem o cookie existente. Renovar o convite para o próximo aparelho mantém as sessões anteriores.
- Deixar a pausa por arquivo explícita no desktop. A página faz a leitura periódica da biblioteca enquanto estiver visível.
- Oferecer o envio secreto por um convite separado. Criar o envio pelo IPC, manter apenas um envio ativo em memória e usar um cookie exclusivo para o primeiro navegador que reivindicar o convite.

## Fronteira de confiança

O navegador na LAN pode ler arquivos compartilhados após o pareamento. Somente o desktop pode publicar arquivos e emitir convites. Uma página de outra origem também pode tentar alcançar o IP local do usuário.

| Risco | Prioridade | Controle |
| --- | --- | --- |
| Adivinhar um PIN em vários endereços da LAN | Alta | PIN uniforme do RNG do SO, expiração em dois minutos, comparação fixa em tempo constante e no máximo cinco erros por emissão, além do limite atual por IP. |
| Resgatar o mesmo convite simultaneamente | Alta | PIN e token longo consomem o mesmo convite sob lock; a emissão só acontece por IPC. |
| Enviar o PIN por navegação de terceiro ou expô-lo na URL | Alta | Cabeçalho dedicado enviado pelo JavaScript local com `fetch` de mesma origem. Sem CORS, sem registro do cabeçalho e sem PIN na URL. |
| Ver um item pausado por um link antigo | Alta | Conferir a publicação de novo ao abrir o arquivo. A página atualiza a lista, e a pausa bloqueia novas solicitações. |
| Cliente lento bloquear os demais | Média | Preservar streams independentes, limites e timeout de escrita. Validar com uma conexão parada enquanto outros downloads terminam. |
| Cookie da biblioteca abrir um envio secreto ou corrida entre destinatários | Alta | Estado separado da biblioteca, convite aleatório e reivindicação atômica. Cookie dedicado e restrito às rotas do envio secreto. |
| Concluir um envio secreto ao desconectar no meio | Alta | Comparar os bytes produzidos com o comprimento anunciado e exigir conclusão da conexão HTTP. Manter o vínculo com o mesmo navegador após interrupção. |
