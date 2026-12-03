# Integração e entrega contínuas

**CI** roda após um push em qualquer branch, quando um PR é aberto, reaberto, recebe novos commits ou é marcado como pronto para revisão. Também atende à fila de merge, quando configurada, e consulta avisos de segurança semanalmente. **Entrega** compila o instalador quando uma tag de versão é enviada e o coloca em um rascunho para revisão.

Um commit local entra na CI depois do push. Para bloquear merges até os testes passarem, torne os checks obrigatórios no ruleset da branch **depois de confirmar uma execução bem-sucedida**.

## Como a CI entra em funcionamento

| Arquivos presentes | Verificações |
| --- | --- |
| `.github/workflows/` | Validação de sintaxe e expressões com `actionlint`. |
| `Cargo.toml` e `Cargo.lock` na raiz | Formatação, Clippy, testes, `cargo audit` e `cargo deny` no Windows. |
| `ui/package.json` e `ui/package-lock.json` | Instalação com `npm ci --ignore-scripts`, lint, formatação, tipos, build e auditoria npm. Vulnerabilidades altas e críticas falham na auditoria npm. |

Versione cada manifest junto ao lockfile. Configure os scripts npm `lint`, `format:check`, `typecheck` e `build` em `ui/package.json`. Para Tauri, use `src-tauri/tauri.conf.json`, inclua o CLI `@tauri-apps/cli` no lockfile npm e configure `frontendDist` para `../ui/dist` e `beforeBuildCommand` para `npm run build`. O workflow de release aponta a pasta de frontend para `ui/`. [Configuração do Tauri](https://v2.tauri.app/reference/config/#buildconfig)

O Dependabot abre PRs semanais de atualização para Actions, Cargo e npm à medida que encontra dependências. Revise cada atualização antes de mesclar. Os workflows usam Actions fixadas por SHA e o código de PR roda com acesso de leitura. [Uso seguro do GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use) · [Configuração do Dependabot](https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference)

## Configuração inicial no GitHub

Depois do primeiro push em `main`, abra **Actions** e confira a primeira execução de **CI**. Em **Settings → Rules → Rulesets**, proteja `main` contra exclusão e force push, exija PR e torne obrigatórios os checks **GitHub Actions** e **Qualidade no Windows**. Se houver outro mantenedor com acesso de escrita, configure a aprovação de revisão. O arquivo `CODEOWNERS` indica quem revisa a infraestrutura. Para repositórios privados, a disponibilidade de Rulesets depende do plano do GitHub. [Rulesets do GitHub](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets)

Antes da primeira versão, configure uma regra para as tags `v*` com criação restrita aos responsáveis por releases e proteção contra alteração e exclusão. Quando o repositório for público, ative o reporte privado de vulnerabilidades nas configurações de segurança. [Rulesets do GitHub](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets) · [Reporte privado](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/configure-vulnerability-reporting/configure-for-a-repository)

## Preparar uma versão para Windows

1. Resolva a licença e a política de assinatura em `DECISIONS.md`. Inclua `LICENSE` e gere `THIRD_PARTY_LICENSES.txt` com os avisos das dependências distribuídas. Use `cargo about` para as licenças Rust, conforme S-1004. O `deny.toml` permite MPL-2.0 para crates específicos da árvore do Tauri. Nos avisos da versão, indique onde obter o código-fonte da versão exata dos componentes MPL-2.0 distribuídos. [FAQ da Mozilla sobre distribuição de executáveis](https://www.mozilla.org/en-US/MPL/2.0/FAQ/#q8-i-want-to-distribute-outside-my-organization-executable-programs-or-libraries-that-i-have-compiled-from-someone-elses-unchanged-mpl-licensed-source-code-either-standalone-or-part-of-a-larger-work-what-do-i-have-to-do)
2. Defina a versão em `src-tauri/tauri.conf.json`, revise os manifests e lockfiles pertinentes, e confira que o commit candidato está em `main` com CI verde.
3. Crie uma tag anotada que corresponda à versão e envie somente essa tag. O exemplo usa `0.1.0`.

   ```powershell
   git switch main
   git pull --ff-only
   git tag -a v0.1.0 -m "SkipSharer v0.1.0"
   git push origin refs/tags/v0.1.0
   ```

4. Em **Actions**, acompanhe **Release Windows**. A execução repete a CI, gera um instalador NSIS para Windows x64 e exige que ele tenha até 30 MB. O instalador, os documentos de licença e `SHA256SUMS.txt` aparecem no rascunho da versão. [Instalador Windows do Tauri](https://v2.tauri.app/distribute/windows-installer/) · [Rascunhos de release](https://cli.github.com/manual/gh_release_create)
5. Baixe o instalador do rascunho, confira o SHA-256, teste instalação e desinstalação, e registre as medições dos limites de desempenho de `FEATURES.md` §0.4. Confira a assinatura se exigida pela política decidida. Revise as notas e publique quando as verificações passarem.

   ```powershell
   Get-FileHash -Algorithm SHA256 .\SkipSharer-v0.1.0-windows-x64-setup.exe
   ```

   Compare a coluna `Hash` com a linha correspondente em `SHA256SUMS.txt`. O checksum verifica os bytes do arquivo. A assinatura do Windows autentica o publicador.
