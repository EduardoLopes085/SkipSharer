# Biblioteca e pareamento persistentes

- Usar o subsistema gráfico em todas as builds do desktop Windows.
- Carregar o catálogo no perfil Windows em segundo plano. Gravar mudanças de forma atômica, preservar IDs e estado de publicação e revalidar o caminho registrado no handle aberto.
- Guardar verificadores de pareamento no perfil Windows, com expiração e revogação. Reusar o registro depois de parar o servidor ou reiniciar o desktop.
- Iniciar o pareamento pela Biblioteca e pela primeira tela do navegador. O painel do desktop mostra o ciclo de dois minutos com um anel e troca o convite quando vence ou é usado.
- Mostrar tipo e tamanho no navegador. Carregar miniaturas de imagens autorizadas sob demanda, com limite de bytes, dimensões e concorrência.

## Fronteiras de confiança

| Risco | Controle |
| --- | --- |
| Caminho editado, inválido ou redirecionado | Catálogo local versionado e limitado. Validar sintaxe ao carregar e comparar o destino pelo mesmo handle usado no download ou na miniatura. |
| Adivinhar ou copiar uma credencial persistente | Gerar 32 bytes aleatórios, guardar o verificador em vez do cookie no disco, comparar em tempo constante e manter revogação. A rede HTTP confiável continua sendo uma premissa. Captura em trânsito precisa de HTTPS com certificado confiável. |
| Ressuscitar um pareamento revogado | Gravar revogações no mesmo registro atômico e carregar apenas a versão atual. Manter convites e envios secretos exclusivamente na memória. |
| Abrir o conteúdo de um arquivo pausado ou secreto pela miniatura | Exigir cookie da biblioteca, resolver somente UUID compartilhado e limitar a resposta a uma imagem gerada pelo servidor. |
| Esgotar CPU ou memória pelo decodificador | Restringir formatos, tamanho, dimensões, concorrência e cache. Carregar miniaturas somente quando visíveis e manter o ícone de tipo quando indisponíveis. |
