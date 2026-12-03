# SECURITY.md — SkipSharer (stack Rust)

Documento normativo. Cada regra tem ID (`S-xxx`) e deve ter pelo menos um teste (ver `docs/TESTING.md`, matriz de segurança). Se uma tarefa enfraquece uma regra, **pare e pergunte**.

## Reporte privado de vulnerabilidades

Use o [formulário privado do GitHub Security Advisories](https://github.com/EduardoLopes085/LocalHost/security/advisories/new). Inclua a versão ou commit, o ambiente, o impacto e detalhes suficientes para investigar. Remova credenciais, tokens e dados pessoais dos anexos.

Se o formulário estiver indisponível, abra uma issue pedindo um canal privado e publique somente o pedido de contato. Combine a divulgação com a manutenção do projeto.

## 0. Modelo de ameaça

**Ativos:** os arquivos do usuário; a integridade do PC; a privacidade do histórico (nomes e caminhos).

**Quem ataca:**
1. Aparelho malicioso ou curioso na mesma Wi-Fi (café, hotel, república, Wi-Fi do trabalho).
2. Página web aberta no navegador do próprio usuário tentando alcançar `localhost`/IP local (CSRF, DNS rebinding).
3. Arquivo ou nome de arquivo hostil (XSS por nome, caminho malicioso, symlink).
4. Cadeia de suprimentos (crates e pacotes npm comprometidos).
5. Malware local do usuário (**fora de escopo**: se o PC já está comprometido, não há defesa).

**Fora de escopo declarado:** atacante com controle do roteador (MITM ativo em HTTP puro); malware no PC; usuário que compartilha o que não deveria.

**Transporte na LAN:** em HTTPS, o navegador valida a cadeia e o IP do certificado apresentado pelo servidor. O app mantém os limites por IP durante o handshake. O modo HTTP deixa o tráfego exposto à interceptação e deve ser usado em redes confiáveis.

## 1. Arquitetura de superfície mínima

| ID | Regra |
|---|---|
| S-101 | **Dois canais**: (a) IPC do Tauri para a UI; (b) HTTP axum para o celular. **Nenhuma API administrativa em HTTP.** Adicionar, remover, criar secreto, configurar: só por IPC |
| S-102 | O servidor HTTP só expõe rotas de **leitura**: `GET /api/files`, `GET /download/{id}`, `GET /thumb/{id}`, `GET /secret/{token}`, pareamento e estáticos. Qualquer outro método responde 405. Qualquer rota nova que escreva exige revisão de segurança |
| S-103 | Sem processo auxiliar (sidecar) nem porta local extra. Menos superfícies, menos ciclo de vida para errar |
| S-104 | A webview do Tauri carrega só os recursos locais do app. Sem conteúdo remoto, sem `remote.urls` |

## 2. Rede e exposição

| ID | Regra |
|---|---|
| S-201 | **Bind no IP privado da interface escolhida** (ex.: `192.168.x.x`), nunca `0.0.0.0` nem `::`. Rejeitar bind em IP público |
| S-202 | Guarda de origem: ao aceitar a conexão, `ConnectInfo<SocketAddr>` deve estar em faixa privada (10/8, 172.16/12, 192.168/16, link-local; `fe80::/10` e `fc00::/7` para IPv6). Fora disso: fechar sem resposta útil |
| S-203 | **Validação do cabeçalho `Host`** contra o IP/porta do servidor (e `skipsharer.local` se houver mDNS). Protege de DNS rebinding. Host inesperado → 421/400 |
| S-204 | **Sem CORS aberto.** Nenhum `Access-Control-Allow-Origin: *`. Sem `Allow-Credentials`. Pré-voo (`OPTIONS`) não é atendido. Como só há `GET` de navegação/`fetch` same-origin, não há necessidade de CORS |
| S-205 | Cabeçalhos em todas as respostas: `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store` (exceto thumbs), `X-Frame-Options: DENY`, `Cross-Origin-Resource-Policy: same-origin`, CSP estrita nas páginas HTML (`default-src 'self'; img-src 'self' data:; frame-ancestors 'none'`) |
| S-206 | Limites: conexões simultâneas globais e por IP (`tower` `ConcurrencyLimit` + semáforo próprio), tamanho de cabeçalho, corpo de requisição ≈ 0 (rotas são `GET`), timeout de leitura de cabeçalho (anti-slowloris), timeout de inatividade em stream de download, número máximo de pedidos por IP/minuto |
| S-207 | **Rate limit de falhas** por IP em rotas de token/PIN (ex.: 5 falhas → bloqueio crescente). Resposta idêntica para qualquer falha |
| S-208 | Firewall: o app **não** altera regras do Windows por conta própria sem consentimento explícito; orienta o usuário a permitir somente em rede **Privada** (F-409) |
| S-209 | Troca de rede/IP: o servidor refaz o bind e invalida QR antigo; nunca cair para `0.0.0.0` como "plano B" |

## 3. Autenticação e tokens

| ID | Regra |
|---|---|
| S-301 | Tokens e PIN vêm de **RNG do SO** (`getrandom`/`rand::rngs::OsRng`). Token: 32 bytes, codificação URL-safe base64 sem padding. Nada de UUID como segredo, nem tempo, nem contador |
| S-302 | Comparação em **tempo constante** (`subtle::ConstantTimeEq`) e sobre valores de tamanho fixo |
| S-303 | Todo token tem **expiração** e é invalidado no uso (pareamento) ou conforme a máquina de estados (secreto). Armazenado só em memória |
| S-304 | **Pareamento (F-207):** o convite de dois minutos e uso único emite um **cookie de dispositivo** aleatório (`HttpOnly; SameSite=Strict; Path=/`). Em HTTPS, o cookie usa `Secure` e prefixo `__Host-`. A mudança de protocolo revoga os verificadores antes de aceitar pedidos. O cookie comprova posse da credencial, sem vínculo com uma chave de cliente |
| S-305 | O token **nunca** vai para logs, mensagens de erro, `Referer` ou histórico. Após pareamento o token na URL é trocado por redirect para uma URL limpa (evita vazar via histórico do navegador) |
| S-306 | PIN alternativo: 6 dígitos, expira em 2 min, no máximo 5 tentativas por emissão, invalidado após tentativas esgotadas |
| S-307 | O ID de item (UUID v4) **não é segredo**; autorização é feita pelo cookie de dispositivo. UUID só evita expor caminho e enumeração trivial |

## 4. Caminhos e arquivos

| ID | Regra |
|---|---|
| S-401 | **Servir só por ID.** O cliente nunca envia caminho, nome de arquivo ou pasta que seja usado para abrir algo. Não existe rota "servir pasta" (sem `ServeDir` sobre diretório do usuário) |
| S-402 | Caminhos são validados **uma vez**, na adição (`ShareablePath`), e revalidados na abertura. O resto do código só aceita `ShareablePath` |
| S-403 | Obter o caminho canônico no próprio handle e simplificar sua representação com `dunce::simplified`; rejeitar: UNC (`\\server\share`, `\\?\UNC\…`), device paths (`\\.\`), nomes reservados (`CON, PRN, AUX, NUL, COM1–9, LPT1–9`, com ou sem extensão), ADS (`arquivo:stream`, `::$DATA`), componente com ponto ou espaço no fim, caracteres de controle |
| S-404 | **Abrir primeiro, checar depois** (anti-TOCTOU): abrir o arquivo, obter `metadata()` **do handle**, exigir arquivo comum (não diretório, não dispositivo, não pipe), então servir. Rejeitar symlink/junction que saia do local original quando o item veio de watch |
| S-405 | No Windows abrir com compartilhamento de leitura (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` via `OpenOptionsExt::share_mode`) para não travar o arquivo do usuário; liberar o handle ao cancelar |
| S-406 | Watch: ignorar symlinks, junctions e reparse points; limite de profundidade e de itens; não seguir para fora da pasta raiz |
| S-407 | Duplicata nível 1: chave = caminho canônico normalizado (minúsculas no Windows). Evita mesmo arquivo duas vezes e ids divergentes |
| S-408 | Pastas do sistema (`C:\Windows`, `%APPDATA%`, `.ssh`, cofres de senha, perfis de navegador) geram **aviso explícito** ao adicionar, não bloqueio silencioso |
| S-409 | O histórico persistido contém caminhos; ele **nunca** é devolvido pelo HTTP. Tipos DTO do HTTP não têm campo de caminho (garantido por tipo, não por convenção) |

## 5. Respostas HTTP

| ID | Regra |
|---|---|
| S-501 | `Content-Disposition: attachment; filename="<fallback ASCII>"; filename*=UTF-8''<percent-encoded>`. Remover `\r`, `\n`, `"`, `\`, `/` e controles do fallback (anti header injection) |
| S-502 | `Content-Type` por extensão em lista segura; padrão `application/octet-stream`. HTML/SVG/JS **nunca** servidos inline: sempre `attachment` + `nosniff` |
| S-503 | `Range`: aceitar um intervalo; vários intervalos, intervalo inválido ou fora do tamanho → `416` com `Content-Range: bytes */len`. Validar com aritmética sem overflow (`checked_*`) |
| S-504 | `ETag` forte/fraco derivado de `(tamanho, mtime, id)`; `If-Range` só retoma se bater; senão devolver arquivo inteiro (`200`) |
| S-505 | **Sem compressão** de downloads (CRIME/BREACH irrelevantes, mas gasta CPU e quebra `Content-Length`) |
| S-506 | Erros ao cliente: corpo curto e genérico, mesmo formato para inexistente/expirado/já usado/não autorizado. Detalhes só em `tracing` (sem token, sem caminho) |
| S-507 | Streaming com buffer fixo (ex.: 64 KiB) e backpressure. Proibido `fs::read`/`Vec<u8>` com o arquivo inteiro |

## 6. Compartilhamento secreto

| ID | Regra |
|---|---|
| S-601 | Estado **só em memória**, em um `Mutex` curto (sem `.await` com o lock). Nada em disco, nada no histórico, nada em log, nada em `/api/files` |
| S-602 | Estados: `Criado → Reivindicado{device} → Concluído` ou `Expirado/Cancelado`. A transição `Criado → Reivindicado` é **atômica** (compare-and-set sob o lock); duas requisições simultâneas: só uma vence |
| S-603 | O aparelho vencedor recebe cookie de dispositivo dedicado; outro aparelho, mesmo com o token, recebe o erro genérico (S-506) |
| S-604 | **Consumo no fim da entrega**: só vira `Concluído` quando o último byte for enviado. Interrupção mantém `Reivindicado` e o mesmo aparelho pode retomar com `Range` até expirar |
| S-605 | Expiração por tempo máximo (padrão 10 min) **e** por inatividade; revogação manual pela UI; encerrar o app destrói tudo |
| S-606 | Download simultâneo no mesmo secreto pelo mesmo aparelho: permitido só para retomada (um stream ativo por vez; novo stream cancela o anterior) |
| S-607 | O token do secreto tem entropia própria (S-301); o QR é gerado só no cliente da UI e não é salvo |

## 7. Histórico e persistência (JSON)

| ID | Regra |
|---|---|
| S-701 | O arquivo JSON é **entrada não confiável** (pode ser editado ou corrompido): `serde` com `deny_unknown_fields`, campo `version`, validação de cada item; item inválido é descartado e registrado, não derruba o app |
| S-702 | Escrita atômica: `tempfile::NamedTempFile` no mesmo diretório → `sync_all` → `persist` (rename). Manter `.bak` da versão anterior. Debounce de gravação; `flush()` no encerramento gracioso |
| S-703 | Local em `%LOCALAPPDATA%\SkipSharer` (via `dirs`), ACL padrão do usuário. Sem segredos nesse arquivo |
| S-704 | Tamanho máximo do arquivo e do número de itens; recusar carregar JSON gigante (anti-DoS por arquivo) |
| S-705 | Caminhos no histórico são revalidados ao carregar e ao servir; item cujo caminho agora é inválido vira "ausente", nunca é servido |

## 8. Segurança do app desktop (Tauri)

| ID | Regra |
|---|---|
| S-801 | `capabilities/` com permissões **mínimas** e explícitas, atreladas ao label da janela. Sem `core:default` amplo e sem permissões de plugin não usadas. Escopo de `dialog` limitado ao seletor; sem `fs` amplo na webview (a leitura de arquivos é no Rust) |
| S-802 | CSP em `tauri.conf.json`: `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src ipc: http://ipc.localhost`. **Sem `unsafe-inline`/`unsafe-eval`**. Sem `*` |
| S-803 | Protocolo de assets desligado. Sem `withGlobalTauri` a menos que necessário. DevTools só em debug |
| S-804 | Comandos IPC: validar todos os argumentos, devolver DTOs próprios, erros sem caminhos internos. Um comando = uma ação; sem "executar comando" genérico |
| S-805 | Instância única (`tauri-plugin-single-instance`): segunda instância apenas foca a primeira |
| S-806 | Plugin `shell` **não instalado**. FFmpeg (se usado) é chamado pelo Rust com `std::process::Command` com **array de argumentos** (sem shell), executável com caminho fixo/validado, timeout, limite de saída, entrada vinda de `ShareablePath` |
| S-807 | Updater: assinatura obrigatória (chave pública no app; privada fora do repositório), canal HTTPS, verificação antes de instalar |
| S-808 | Nomes de arquivos exibidos na UI via JSX (texto). Proibido `dangerouslySetInnerHTML`. Na página do celular, `textContent` |

## 9. Código Rust e dependências

| ID | Regra |
|---|---|
| S-901 | `#![forbid(unsafe_code)]` em `skipsharer-core` e `skipsharer-server`. `unsafe` em `src-tauri` só com justificativa em comentário e aprovação |
| S-902 | Sem `unwrap()`, `expect()`, `panic!`, `unreachable!` fora de testes. Lints `clippy::unwrap_used`, `clippy::expect_used`, `clippy::panic`, `clippy::indexing_slicing`, `clippy::arithmetic_side_effects` (nas partes de Range) como `deny` |
| S-903 | `CatchPanicLayer` no roteador: um bug em uma requisição não derruba o servidor |
| S-904 | Aritmética de Range/tamanhos com `checked_*`/`saturating_*`; conversões `u64 → usize` com `try_from` |
| S-905 | Dependências: `cargo audit` e `cargo deny` (licenças, bans, advisories) no CI; `Cargo.lock` versionado; poucas dependências; fixar versões e revisar cada nova; `npm audit` + `package-lock.json` para a UI; instalar com `--ignore-scripts` quando possível |
| S-906 | Builds de release com `lto`, `codegen-units = 1`, `panic = "abort"` **somente** se `CatchPanicLayer` não for necessário; caso contrário manter `unwind` (decisão registrada em `DECISIONS.md`). `strip = true` |
| S-907 | Logs com `tracing`: sem tokens, sem caminhos completos em nível `info` (só nome); rotação com limite de tamanho |

## 10. Cadeia de suprimentos e distribuição

| ID | Regra |
|---|---|
| S-1001 | CI no GitHub Actions com permissões mínimas (`contents: read`), ações fixadas por SHA |
| S-1002 | Releases com checksums SHA-256 publicados; assinatura de código quando houver certificado (decisão em aberto) |
| S-1003 | `SECURITY.md` na raiz do repositório público com canal de reporte de vulnerabilidade (GitHub Security Advisories) |
| S-1004 | Licença e `THIRD_PARTY_LICENSES` gerados (`cargo about`) |

## 11. Checklist de revisão (resumo; versão completa em `docs/CODE_REVIEW.md`)

- [ ] Alguma rota HTTP nova que não seja leitura?
- [ ] Algum caminho ou nome vindo do cliente chega ao sistema de arquivos?
- [ ] Algum campo de caminho pode vazar em DTO HTTP, log ou erro?
- [ ] Algum `unwrap`/`expect`/índice direto/aritmética sem `checked`?
- [ ] Lock mantido durante `.await`?
- [ ] Token comparado com `==`?
- [ ] Nova permissão em `capabilities/`? Nova dependência?
- [ ] Todo erro devolvido ao cliente é genérico?
- [ ] Existe teste de segurança novo para o que mudou?
