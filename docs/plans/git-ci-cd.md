# Base de Git e CI/CD

## Entrega

- Definir arquivos locais e artefatos ignorados pelo Git, preservando os lockfiles de Cargo e npm.
- Validar os workflows desde a fase de especificação e ativar checagens reais conforme os manifests entrarem no repositório.
- Preparar a entrega de um instalador Windows x64 em um rascunho de GitHub Release, com SHA-256, sem escolher a licença ou a política de assinatura.
- Documentar contribuição, revisão de PRs, reporte privado e preparação de releases.

## Critérios de aceite

- `actionlint` valida todos os workflows e os passos de PR usam permissão de leitura.
- `just check` termina com sucesso e informa as checagens ainda indisponíveis no repositório inicial. Um manifest sem lockfile falha, assim como uma tentativa de release sem o projeto completo.
- `git check-ignore` reconhece saídas locais e deixa manifests, configurações compartilhadas e lockfiles elegíveis para versionamento.
- O pipeline de release executa a CI, aceita somente tags estáveis sobre commits de `main`, exige os documentos de licença, aplica o teto do instalador e envia o instalador e seu checksum a um rascunho.
