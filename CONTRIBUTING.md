# Como contribuir

Abra uma issue para relatar um bug ou propor uma mudança no comportamento do SkipSharer. Para vulnerabilidades, use o canal privado descrito na [política de segurança](SECURITY.md).

## Abra um pull request

1. Crie uma branch a partir de `main` com `git switch -c minha-mudanca`. Se estiver contribuindo sem acesso de escrita, trabalhe a partir de um fork.
2. Leia [AGENTS.md](AGENTS.md) para as convenções do projeto e consulte os critérios de aceite relacionados em [FEATURES.md](FEATURES.md) e [SECURITY.md](SECURITY.md).
3. Faça as mudanças e rode `just check`. Quando houver um crate, você também pode testar somente aquela parte do código com `cargo test -p skipsharer-core --locked` a partir da raiz.
4. Revise `git status --short` e adicione os arquivos desejados com `git add <arquivo>`. Crie um commit descrevendo a mudança e envie sua branch com `git push -u origin minha-mudanca`.
5. Abra um pull request para `main`, preencha o template e acompanhe os resultados na aba **Checks**. Identifique verificações pendentes e anexe evidências anonimizadas quando ajudarem na revisão.

## Comandos do projeto

| Comando | O que verifica |
| --- | --- |
| `just check` | Formatação, Clippy e testes do Rust. Lint, formatação, tipos e build da UI. |
| `just lint` | Formatação do Rust e avisos do Clippy. |
| `just test` | Testes do workspace Rust. |
| `just ui-check` | Lint, formatação, verificação de tipos e build da UI. |
| `just audit` | Avisos de segurança e políticas de dependências Rust e npm. |

Use Git, o PowerShell do Windows e [`just`](https://github.com/casey/just#installation) para o fluxo local. Quando os manifests entrarem, os comandos correspondentes também requerem Rust com `rustfmt` e `clippy`, Node.js 24, npm e os pré-requisitos do Tauri no Windows. Para rodar a auditoria Rust localmente, instale as versões de `cargo-audit` e `cargo-deny` registradas na CI. [Pré-requisitos do Tauri](https://v2.tauri.app/start/prerequisites/#windows) · [Workflow da CI](.github/workflows/ci.yml)
