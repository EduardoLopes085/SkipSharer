# AGENTS.md — SkipSharer

App desktop open-source (Windows primeiro, Linux depois) que serve arquivos do PC para o navegador do celular pela LAN, sem cabo. Segurança e performance são requisitos críticos, não extras.

**Stack:** Rust (workspace Cargo) · Tauri 2 (casca, bandeja, IPC) · axum (servidor público da LAN) · React + Vite + TypeScript (`ui/`) · página do celular em HTML/CSS/JS puro (`web/`, embutida no binário).

## Leia sob demanda (não carregue tudo)

| Quando | Leia |
|---|---|
| Qualquer tarefa não trivial | `docs/CONTEXT.md` (mapa, glossário, invariantes, status) |
| Mexe em rota, caminho, token, cabeçalho, IPC, subprocesso | `docs/SECURITY.md` (a seção que se aplica) |
| Escreve ou corrige testes | `docs/TESTING.md` |
| Decisão de arquitetura ou dúvida do "por quê" | `docs/DECISIONS.md` |
| Feature grande ou refatoração (mais de ~3 arquivos) | `docs/PLANS.md` e crie um plano em `docs/plans/` |
| Pegar a próxima tarefa | `docs/TASKS.md` |
| Revisar um diff | `docs/CODE_REVIEW.md` |

## Comandos (rode com `-p <crate>` sempre que possível)

- `just check`: fmt + clippy + testes + typecheck da UI (porta de "pronto")
- `just lint` · `just test` · `just ui-check` · `just audit`
- `cargo test -p skipsharer-core` (escopo de um crate)
- Nunca `--all-features` em execução local de rotina.

## Invariantes (nunca quebre; texto completo em `docs/SECURITY.md`)

1. O servidor público só lista e baixa. **Não existe API administrativa em HTTP.** A UI fala com o Rust por comandos do Tauri (IPC).
2. Arquivos são servidos **só por id** (UUID). Caminho nunca vem do cliente nem sai pela rede.
3. Caminhos são validados em `skipsharer-core::paths` antes de qualquer uso, e o arquivo é **aberto antes de checar** (nada de verificar-depois-usar).
4. Bind só no IP privado da LAN (nunca `0.0.0.0`); conexões de IP não privado são recusadas.
5. Tokens: 32 bytes do SO, expiração, comparação em tempo constante, nunca em log.
6. Compartilhamento secreto: só em memória, 1 aparelho, consumido só ao concluir.
7. `#![forbid(unsafe_code)]` em `core` e `server`. Sem `unwrap`/`expect`/`panic!` fora de testes.
8. Nomes de arquivo são entrada hostil: nunca em HTML cru, nunca em cabeçalho sem codificar.

## Regras de trabalho

- Plano antes de código em tarefas grandes. Teste que define "pronto" antes da implementação; para regras de segurança, o teste vem primeiro.
- Uma tarefa por conversa. Leia arquivos específicos, não pastas.
- Pergunte antes de: adicionar ou atualizar dependência, mudar a toolchain, mexer em `capabilities/` do Tauri, mudar um invariante.
- Nunca: commitar segredos/chaves/`.env`; suprimir lint só para passar (`#[allow]` sem justificativa); usar `unsafe` para contornar o borrow checker.
- Identificadores e comentários de código em inglês. Textos que o usuário vê (UI, mensagens de erro públicas) em pt-BR.
- Prefira código simples a abstração. Trait só onde há motivo real para trocar a implementação (ex.: `HistoryStore`).

## Skills
- Código Rust: use `$rust-skills`.
- Interface (`ui/` e `web/`): use `$impeccable`.
- Mudança que mexe com rede, arquivos ou IPC: rode `$security-threat-model` antes de implementar.
- Comandos com saída longa (git, testes, build): prefixe com `rtk`.
- Em conflito entre uma skill e este arquivo, este arquivo vence.

## Pronto quando

`just check` passa, os testes do que você mudou existem e passam, e nada nas invariantes foi enfraquecido. Se aprendeu algo durável (fato verificado, decisão), atualize `docs/CONTEXT.md` ou `docs/DECISIONS.md` com **uma ou duas linhas**. Não registre histórico da tarefa.

## Final da tarefa

Responda com: o que mudou, quais comandos rodou e o resultado, e riscos ou pendências. Sem recapitular passos.
