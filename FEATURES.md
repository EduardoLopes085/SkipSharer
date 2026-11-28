# FEATURES.md — SkipSharer

Especificação comportamental. Cada funcionalidade diz **o que faz**, **como se comporta**, **o que NÃO deve fazer** e **como saber que está pronta**. Se algo não está aqui, o agente **não inventa**: pergunta ou registra em `docs/DECISIONS.md > Em aberto`.

Legenda: **[MVP]** primeira versão usável · **[V1]** versão 1.0 · **[Futuro]** não implementar ainda.
IDs (`F-xxx`) são estáveis e usados em `TASKS.md` e nos testes. Regras de segurança (`S-xxx`) estão em `SECURITY.md`.

Esta especificação descreve **comportamento**, não tecnologia de interface. A camada de apresentação (hoje Tauri + React; ver `DECISIONS.md` O-011) é trocável sem alterar nada abaixo.

---

## 0. Produto

### 0.1 O que é
App desktop (Windows primeiro, Linux depois) que serve arquivos para serem escolhidos e compartilhados entre PC e outros aparelhos através de um link que deve ser acessado pelo navegador de outro aparelho na mesma rede Wi-Fi. Gratuito, código aberto, 100% local.

### 0.1b Como funciona (visão de ponta a ponta)
1. O usuário abre o app no PC (a janela é a **UI desktop**) e adiciona arquivos ou pastas. Cada arquivo vira um **item** guardado no **histórico** (nome + caminho, data de compartilhamento, tipo e outras descrições em JSON). O histórico persiste: o arquivo pode ser compartilhado de novo depois, sem escolher outra vez. O desktop é responsável por manter a comunicação na LAN funcionando. 
2. O app sobe, no mesmo processo, um **servidor HTTP na LAN**, no IP privado do PC e numa porta fixa, por exemplo `http://192.168.0.15:4440/`. Importante: o celular **não** consegue usar `localhost` (isso aponta para o próprio celular); o app mostra o endereço com o IP real do PC, em QR e em texto.
3. O celular ou outro dispositivo abre esse endereço no navegador (pareando por QR, F-207) e vê a **página de compartilhamento** (frontend do celular, `web/`): uma biblioteca com os itens que estão sendo compartilhados. Tocar em um item inicia o download. Essa página também deve ter a função de enviar um ítem para o desktop que é responsável pela aplicação.
4. Vários aparelhos podem baixar ao mesmo tempo; downloads interrompidos retomam.
5. Há um modo **secreto** à parte: link de uso único para um aparelho, que não entra no histórico nem na biblioteca, o compartilhamento será feito através de um QR CODE gerado internamente que deve ser lido pelo celular e autorizará o download, outra opção para que funcione para desktops de uma mesma rede seria gerar um ítem anônimo que solicita um código, esse código é gerado pelo aparelho que detem o ítem. 
6. Há **dois frontends independentes**: a UI desktop (administra, fala com o Rust por IPC) e a página do celular (só lê, baixa, fala com o servidor por HTTP e envia arquivos). Ambos usam os mesmos temas.

**Histórico × compartilhando agora:** todo item fica no histórico; cada item tem o interruptor **Compartilhando / Pausado**. O celular só vê os itens `Compartilhando`. Itens novos entram como `Compartilhando`. Assim o usuário lembra de arquivos antigos sem expô-los. (Padrão proposto; confirmar com o dono do projeto fazendo sugestões de soluções.)

### 0.2 Não-objetivos (o agente NUNCA implementa isso)
- Nada de nuvem, conta, login, telemetria, analytics, relatório de erro automático, verificação de licença ou qualquer chamada de rede para fora da LAN (a única exceção é o updater assinado, F-410, e somente se o usuário ativar).
- Nada de acesso pela internet (sem relay, sem túnel, sem port-forward, sem UPnP).
- Nada de sincronização de pastas, backup, versionamento ou "pasta espelhada". Só serve arquivos que o usuário escolheu.
- Nada de navegar o disco do PC pelo celular. O celular só vê a lista de itens compartilhados.
- Nada de editar, renomear, mover ou apagar arquivos do usuário. O app **nunca escreve** em arquivo compartilhado.
- Nada de executar comandos recebidos pela rede. Nada de controle remoto do PC.
- Nada de app nativo Android (o celular usa só o navegador).
- Nada de múltiplos usuários, permissões por usuário ou contas.
- Nada de pré-visualização de conteúdo de documentos no servidor (só thumbnail de imagem, F-109).

### 0.3 Regras que valem para TODA funcionalidade
1. Nunca bloquear a thread da interface. Toda E/S de disco ou rede é assíncrona ou em `spawn_blocking`.
2. Nunca travar o arquivo do usuário: o usuário deve conseguir renomear/apagar/mover o arquivo a qualquer momento (o download em andamento pode falhar, o arquivo do usuário não fica preso).
3. Nunca vazar caminho, token ou segredo em: resposta HTTP, log em `info`, mensagem de erro ao celular, evento, nome de arquivo temporário.
4. Nunca silenciar erro (`let _ =` em operação que pode falhar sem log). Falha vira estado visível ou log.
5. Nada de polling quando existe evento; nada de timer rodando sem necessidade (CPU ~0% parado).
6. Nenhuma funcionalidade cresce memória proporcional ao tamanho de arquivo.
7. Texto para o usuário em pt-BR, curto, sem jargão, sem "Erro 0x…". Detalhe técnico vai para o log.
8. Estado vazio, carregando e erro existem em toda tela. Nunca tela em branco.

### 0.4 Orçamentos de desempenho (são requisitos, com teste em `TESTING.md`)
| Métrica | Meta | Teto (falha o build de release) |
|---|---|---|
| Abrir app até **janela interativa** (frio, SSD) | < 600 ms | 1,5 s |
| Reabrir janela a partir da bandeja | < 300 ms | 800 ms |
| Fechar janela | imediato (< 100 ms) | 300 ms |
| Encerrar app (Sair) | < 500 ms | 2 s (depois força) |
| RAM parado na bandeja (somando todos os processos do app) | < 60 MB | 100 MB |
| RAM com janela aberta (somando todos os processos) | < 150 MB | 400 MB |
| RAM durante download de 2 GB, 3 clientes | repouso + 20 MB | repouso + 50 MB |
| CPU parado | ~0% | < 0,5% |
| Quadros da animação na UI | 60 fps sem queda perceptível | — |
| Instalador | < 15 MB | 30 MB |

Regras de inicialização: a janela aparece **antes** de qualquer varredura de pasta, hash, thumbnail ou carga completa do histórico. O servidor sobe depois da janela (ou em paralelo, nunca antes e bloqueando). O histórico carrega em segundo plano; a lista aparece quando pronta.

---

## 1. Núcleo — itens e histórico

### F-101 · Item compartilhado [MVP]
**O que é:** registro de um arquivo que o usuário quer compartilhar: `id` (UUID v4), `display_name`, `path` (validado), `size`, `mtime`, `mime`, `added_at`, `source` (`manual`|`watch`), `status` (`active`|`missing`), `shared` (bool: `Compartilhando`/`Pausado`; padrão `true`).
**Comportamento:** o `id` nunca muda enquanto o item existir; `display_name` é o nome do arquivo (último componente) e é só texto de exibição.
**NÃO deve:** usar o `id` como segredo; usar `display_name` para localizar arquivo; guardar conteúdo do arquivo; guardar hash por padrão.
**Aceite:** round-trip serializar/desserializar sem perda; `id` estável após reiniciar o app.

### F-102 · Validação de caminho [MVP]
**O que faz:** transforma um caminho bruto em `ShareablePath` ou recusa com motivo (enum).
**Aceita:** caminho absoluto de arquivo comum, existente, legível.
**Recusa (cada um com teste):** relativo; `..`; diretório; dispositivo/pipe; UNC (`\\srv\x`, `\\?\UNC\…`); caminho de dispositivo (`\\.\`); nome reservado do Windows (`CON, PRN, AUX, NUL, COM1-9, LPT1-9`, com ou sem extensão); fluxo alternativo (`a.txt:x`, `::$DATA`); componente terminando em ponto ou espaço; caracteres de controle; vazio.
**Comportamento:** canonicaliza (`dunce`, sem prefixo `\\?\`); revalida na adição **e** toda vez que for abrir para servir.
**NÃO deve:** confiar em validação feita pela interface; aceitar o caminho "porque o usuário escolheu no seletor"; seguir symlink/junction silenciosamente para fora do local original em itens de watch; lançar `panic` em qualquer entrada.
**Aviso (não bloqueio):** pastas sensíveis (`C:\Windows`, `AppData`, `.ssh`, perfis de navegador, cofres de senha) pedem confirmação explícita do usuário.
**Aceite:** todos os casos acima nos testes; teste de propriedade: nenhuma string arbitrária causa panic.

### F-103 · Detecção de duplicata (nível 1) [MVP]
**Comportamento:** chave = caminho canônico normalizado (minúsculas no Windows). Adicionar o mesmo arquivo de novo **devolve o item existente** (mesmo `id`) e a interface mostra "já estava na lista".
**NÃO deve:** comparar por nome ou tamanho; calcular hash; criar segundo item; mudar o `id` do existente.
**Aceite:** `C:\a\Foo.txt` e `c:\A\foo.txt` → mesmo item.

### F-104 · Histórico persistente (JSON) [MVP]
**Comportamento:** arquivo versionado (`version`), em `%LOCALAPPDATA%\SkipSharer\history.json`. Escrita atômica (arquivo temporário no mesmo diretório → `sync_all` → rename), `.bak` da versão anterior, gravação com debounce (agrupa mudanças), `flush()` no encerramento. Atrás do trait `HistoryStore`.
**Ao carregar:** trata o arquivo como **entrada hostil**: campo desconhecido ou item inválido → item descartado e registrado no log, app continua. JSON truncado → usa `.bak`. Ambos ruins → inicia vazio, preserva o ruim como `history.corrupt-<data>.json` e avisa o usuário uma vez. `version` maior que a conhecida → não sobrescreve; avisa.
**NÃO deve:** gravar a cada clique; gravar na thread da UI; reescrever o arquivo se nada mudou; guardar token, secreto ou cookie; carregar arquivo acima do limite (ex.: 50 MB) ou com mais itens que o limite; apagar o `.bak` antes da nova gravação ser confirmada.
**Aceite:** simular crash entre temp e rename não corrompe; 1.000 adições seguidas geram poucas gravações.

### F-105 · Item ausente [MVP]
**Comportamento:** se o arquivo não existe mais ou o caminho ficou inválido, o item vira `missing`: aparece na biblioteca com aviso, **não** é listado para o celular, não é servido. Se reaparecer, volta a `active` (revalidando).
**NÃO deve:** apagar o item automaticamente; servir um arquivo diferente que ocupou o mesmo caminho sem ETag novo; fazer varredura periódica (verifica sob demanda: ao abrir a biblioteca e ao receber pedido de download).
**Aceite:** apagar arquivo → item `missing` sem erro; restaurar → `active`.

### F-106 · Remover da lista [MVP]
**Comportamento:** remove do histórico e deixa de servir imediatamente (downloads em andamento terminam ou são cancelados conforme configuração; padrão: continuam até acabar).
**NÃO deve:** apagar o arquivo do disco; pedir confirmação para o caso simples (existe desfazer por alguns segundos).
**Aceite:** arquivo continua no disco; novo pedido de download → 404 genérico.

### F-107 · Pasta observada (watch) [V1]
**Comportamento:** usuário escolhe pastas; arquivos novos viram itens (`source=watch`). Usa eventos do SO (`notify`) com debounce; só adiciona quando o tamanho estabiliza (arquivo terminou de ser escrito). Remover a pasta da lista de watch **não** remove os itens já adicionados (pergunta).
**Ignora:** temporários (`*.part`, `*.crdownload`, `*.tmp`, `~$*`), ocultos e de sistema, symlinks/junctions/reparse points, subpastas além da profundidade configurada (padrão 3).
**NÃO deve:** varrer a pasta inteira no startup antes de a janela aparecer (varredura inicial é em segundo plano e com limite); seguir links para fora da raiz; adicionar mais que o limite de itens; usar polling; observar a raiz do disco (`C:\`) nem pastas do sistema (recusa).
**Aceite:** copiar arquivo grande para a pasta só o adiciona depois de concluído; pasta com 100 mil arquivos não congela a UI nem ultrapassa o teto de RAM.

### F-108 · Limites configuráveis [V1]
Máx. de itens (padrão 5.000), profundidade do watch, tamanho máx. do histórico. Ao atingir: avisa e para de adicionar; **nunca** descarta itens antigos em silêncio.

### F-109 · Thumbnails de imagem [V1]
**Comportamento:** para imagens (jpg, png, webp, gif), gera miniatura (ex.: 256 px, jpeg qualidade média) em `spawn_blocking`, sob demanda e em fila com concorrência 1–2; cache em disco com limite de tamanho total e remoção do mais antigo (LRU); chave = `(id, mtime, size)`.
**NÃO deve:** gerar no startup; gerar na thread do servidor ou da UI; decodificar imagem acima de um limite de dimensões/bytes (anti "bomba de descompressão"); chamar programa externo; gerar para vídeo na V1 (decisão O-009); guardar thumbs de itens removidos; falhar a lista se a thumb falhar (usa ícone genérico).
**Aceite:** imagem de 100 MP é recusada sem estourar RAM; thumb corrompida → ícone.

---

## 2. Servidor da LAN (somente leitura)

### F-201 · Interface e porta [MVP]
**Comportamento:** escolhe o IP privado da interface ativa (prefere Wi-Fi/Ethernet, ignora VPN, Hyper-V, WSL, Docker, loopback). O usuário pode trocar nas configurações. Porta padrão fixa e memorizada (para o QR continuar válido); se ocupada, tenta a seguinte e informa.
**Se o IP mudar** (reconexão, troca de rede): refaz o bind no novo IP, atualiza QR/link, invalida pareamentos pendentes, avisa discretamente.
**NÃO deve:** escutar em `0.0.0.0`, `::` ou IP público, **nem como plano B**; abrir porta no roteador (UPnP); mexer no firewall sem consentimento; expor o servidor se não houver rede privada (mostra "Sem rede").
**Aceite:** sem interface privada → servidor desligado, UI explica; bind em IP público é recusado por teste.

### F-202 · Lista de arquivos `GET /api/files` [MVP]
**Retorna:** `[{ id, name, size, mime, thumb: bool }]`, só itens `active` **e** `shared=true`, ordenados por `added_at` desc. Itens pausados não aparecem e `/download/{id}` deles responde igual a inexistente.
**NÃO deve:** conter caminho, pasta, mtime absoluto, `source`, nem dados de itens secretos; aceitar parâmetros que alterem estado; paginar com offset caro (se houver paginação, por cursor, limite máx. por página).
**Aceite:** varredura por regex na resposta não encontra separador de caminho nem o diretório do arquivo.

### F-203 · Download `GET /download/{id}` [MVP]
**Comportamento:** valida autorização (F-207) → resolve `id` → revalida `ShareablePath` → **abre o arquivo** → lê `metadata()` do handle, exige arquivo comum → streaming com buffer fixo (64 KiB) e `Content-Length` correto.
**Cabeçalhos:** `Content-Disposition: attachment` com `filename*` (UTF-8, RFC 5987) e fallback ASCII sanitizado; `Content-Type` seguro (padrão `application/octet-stream`); `X-Content-Type-Options: nosniff`; `Accept-Ranges: bytes`; `ETag`; `Last-Modified`.
**NÃO deve:** ler o arquivo inteiro na memória; comprimir; servir HTML/SVG/JS como `inline`; aceitar caminho ou nome vindo da URL; seguir redirecionamento; vazar se o item existe, expirou ou foi negado (mesma resposta genérica); manter o arquivo aberto depois do fim ou do cancelamento.
**Aceite:** arquivo de 5 GiB sem crescer RSS; nome com `"`, CRLF, emoji não injeta cabeçalho; cancelar o cliente e renomear o arquivo no Windows funciona logo em seguida.

### F-204 · Range e retomada [MVP]
**Comportamento:** aceita **um** intervalo (`bytes=a-b`, `a-`, `-n`) → `206` com `Content-Range`. `If-Range` com ETag igual → 206; diferente → `200` completo. Intervalo inválido, fora do tamanho ou **múltiplo** → `416` com `Content-Range: bytes */len`.
**ETag:** derivado de `(tamanho, mtime, id)`; muda se o arquivo mudar.
**NÃO deve:** panicar com números gigantes; usar aritmética sem `checked_*`; devolver dois trechos (multipart/byteranges); retomar sobre arquivo alterado.
**Aceite:** casos de `TESTING.md > Range` + proptest.

### F-205 · Concorrência [MVP]
**Comportamento:** vários aparelhos baixam o mesmo arquivo ao mesmo tempo, cada um com stream independente. Limites: conexões globais (padrão 32), por IP (padrão 6), downloads ativos (padrão 8); acima disso, `503` com `Retry-After`.
**NÃO deve:** manter buffer grande por conexão; serializar downloads em fila única; deixar um cliente lento prender recursos (timeout de inatividade do stream, padrão 60 s sem progresso).
**Aceite:** 10 clientes no mesmo arquivo; um cliente lento não atrasa os outros.

### F-206 · Guardas do servidor [MVP]
IP de origem privado; validação de `Host`; sem CORS; cabeçalhos de segurança; timeout de cabeçalho (anti-slowloris); limite de tamanho de cabeçalho; corpo de requisição ~0; `CatchPanicLayer`; rate limit de falhas. Detalhe em `SECURITY.md` §2.
**NÃO deve:** ter exceção "só em modo debug" que afrouxe isso em release; logar corpo ou cabeçalhos de autenticação.

### F-207 · Pareamento do celular [V1]
**Fluxo:** UI mostra QR (e link curto + PIN de 6 dígitos como alternativa). O celular abre o link, o servidor troca o token de pareamento (uso único, ~2 min) por **cookie de dispositivo** e redireciona para URL limpa. Sem cookie válido, `/api/files`, `/download` e `/thumb` respondem `401` genérico.
**UI:** lista aparelhos pareados (nome do navegador/modelo aproximado, último uso) e permite revogar um ou todos. Opção "exigir pareamento" (padrão ligado) — desligar mostra aviso de risco.
**NÃO deve:** reutilizar token; aceitar PIN após 5 erros; guardar o cookie no PC que compartilha (o perfil Windows guarda somente o verificador protegido); colocar token em log, `Referer` ou histórico do navegador (por isso o redirect); permitir pareamento a partir de IP público. O pareamento sobrevive ao reinício com validade de um ano e pode ser revogado.
**Aceite:** token usado duas vezes → falha idêntica a token inexistente; 5 PINs errados bloqueiam.

### F-208 · Cancelamento e quedas [MVP]
**Comportamento:** quando o cliente fecha ou a rede cai, o servidor detecta, libera o handle do arquivo e o permit de concorrência imediatamente.
**NÃO deve:** esperar timeout longo para liberar o arquivo; deixar task órfã.
**Aceite:** teste de abortar 100 downloads e verificar zero handles abertos.

### F-209 · ZIP de seleção [V1]
**Comportamento:** o celular seleciona vários itens e baixa um `.zip` gerado **em streaming** (modo "store", sem compressão, ou compressão leve configurável), sem arquivo temporário.
**NÃO deve:** gravar o ZIP em disco; ler tudo na memória; incluir itens `missing`; aceitar lista de caminhos (só ids); estourar limite de itens por ZIP (padrão 200); usar nomes duplicados sem renomear (`nome (2).ext`).
**Aceite:** ZIP de 3 × 1 GB com RSS constante; abre no Windows e no Android.

### F-210 · Rota de thumbnails `GET /thumb/{id}` [V1]
Autorizada como o download; `Cache-Control` e `ETag` pela chave da thumb; `404` genérico se não houver. **NÃO deve** gerar thumb dentro da requisição de forma bloqueante nem aceitar tamanho como parâmetro.

---

## 3. Compartilhamento secreto

### F-301 · Criar compartilhamento secreto [V1]
**Comportamento:** o usuário escolhe um arquivo (validado por F-102) e opcionalmente a validade (padrão 10 min, máx. 60 min). O app gera token de 32 bytes do SO e mostra QR/link. Nada é persistido: nem histórico, nem disco, nem log com o token.
**NÃO deve:** criar item no histórico; aparecer em `/api/files`; reaproveitar token; gerar thumb; aceitar mais de N secretos simultâneos (padrão 5).
**Aceite:** varrer o diretório de dados após criar → nenhum vestígio.

### F-302 · Reivindicação por um aparelho [V1]
**Comportamento:** o primeiro aparelho que abrir `/secret/{token}` vira o dono (estado `Reivindicado{device}`) e recebe cookie dedicado. A transição é atômica (compare-and-set sob lock curto, sem `.await`).
**NÃO deve:** permitir que dois aparelhos reivindiquem (50 requisições simultâneas → exatamente 1 vence); responder de forma distinguível para outro aparelho, token expirado, cancelado ou inexistente (resposta idêntica byte a byte).

### F-303 · Consumo no fim [V1]
**Comportamento:** só vira `Concluído` quando o **último byte** foi enviado. Se cair no meio, o mesmo aparelho (mesmo cookie) retoma por Range até expirar. Só um stream ativo por vez (novo cancela o anterior).
**Ao concluir:** o segredo é destruído e a UI notifica "Entregue a <aparelho>".
**NÃO deve:** queimar o link por falha de rede; permitir segundo download completo; permitir outro aparelho depois de reivindicado.

### F-304 · Expiração e revogação [V1]
Expira por tempo total e por inatividade; botão "cancelar" na UI revoga na hora; fechar o app destrói todos. Contagem regressiva na UI sem timer por segundo no backend (a UI calcula com o instante de expiração). **NÃO deve** estender a validade automaticamente.

---

## 4. Aplicativo desktop

### F-401 · Inicialização [MVP]
**Ordem:** instância única → mostra janela (ou só bandeja se iniciou com o Windows) → carrega config e histórico em segundo plano → sobe servidor → (V1) inicia watch e thumbs sob demanda.
**NÃO deve:** bloquear a janela esperando disco ou rede; abrir segunda instância (a segunda só foca a primeira); pedir permissão de administrador; escrever fora de `%LOCALAPPDATA%\SkipSharer`.
**Aceite:** meta da §0.4; teste de cronômetro.

### F-402 · Adicionar arquivos [MVP]
**Comportamento:** seletor nativo (vários arquivos) e arrastar-e-soltar. Cada arquivo passa por F-102/F-103; resultado por arquivo (adicionado, já existia, recusado + motivo) em um resumo único, não um popup por arquivo.
**NÃO deve:** adicionar pasta inteira sem o usuário pedir explicitamente "pasta observada"; congelar a UI com muitos arquivos (processa em lotes); aceitar arrastar de fonte que não seja arquivo.

### F-403 · Biblioteca [MVP]
**Comportamento:** lista com nome, tamanho, tipo, status, miniatura (V1); busca por nome; ordenação; ações por item: interruptor Compartilhando/Pausado, copiar link, mostrar no Explorer, remover. Filtro "Compartilhando agora" × "Todo o histórico". QR da biblioteca sempre acessível. Lista virtualizada.
**NÃO deve:** mostrar o caminho completo por padrão (só no detalhe, sob clique); renderizar nome como HTML; recarregar a lista inteira a cada evento (atualização incremental); animar propriedades que causam layout (só `transform`/`opacity`); ignorar `prefers-reduced-motion`.
**Estados:** vazio ("Arraste arquivos aqui"), carregando, erro, sem rede.

### F-404 · Tela Secreto [V1]
Escolher arquivo, validade, mostrar QR e contagem regressiva, estado (aguardando / baixando / entregue / expirado), cancelar. **NÃO deve** mostrar o token em texto por padrão nem salvá-lo.

### F-405 · Tela Pastas [V1]
Adicionar/remover/pausar pastas observadas, profundidade, contagem de itens vindos de cada pasta. **NÃO deve** permitir adicionar raiz de disco ou pasta do sistema.

### F-406 · Configurações [V1]
Interface de rede, porta, exigir pareamento, validade padrão do secreto, limites, tema (claro, escuro, oceano; seguir o sistema), iniciar com o Windows (desligado por padrão), idioma pt-BR.
**NÃO deve:** aplicar mudança de rede/porta sem avisar que pareamentos serão invalidados; ter opção que desligue as proteções de §2 (ex.: "permitir qualquer IP") — se for necessário no futuro, só como decisão registrada.
Configuração em `config.json` com as mesmas regras de F-104 (atômico, validado, versionado).

### F-407 · Bandeja e ciclo de vida da janela [MVP]
**Comportamento:** fechar a janela (X) **destrói a janela/webview** e mantém o app vivo na bandeja com o servidor rodando. Clique na bandeja reabre. Menu: Abrir, Pausar compartilhamento, Sair. "Pausar" derruba o servidor (nada escutando) e sinaliza visualmente.
**NÃO deve:** manter a webview oculta em memória; deixar o app sem ícone na bandeja; usar CPU para animar o ícone.

### F-408 · Progresso de downloads [V1]
Mostra downloads ativos (aparelho, arquivo, %, velocidade). Eventos do backend para a UI no máximo 5/s, agregados. **NÃO deve** enviar um evento por chunk; **NÃO deve** manter histórico de downloads em disco.

### F-409 · Firewall do Windows [MVP]
No primeiro uso, se o celular provavelmente não conseguirá conectar, explica em passos curtos que a rede precisa estar como **Privada** e o app permitido, com botão para abrir a configuração do Windows. Oferece "testar conexão" (abre a URL pelo IP do próprio PC).
**NÃO deve:** alterar regras de firewall sozinho; pedir para desativar o firewall; liberar perfil Público.

### F-410 · Instalação e atualização [V1]
Instalador pequeno, instalação por usuário (sem admin), desinstalador limpo (pergunta se apaga dados). Atualizador **opcional**, assinado, verifica antes de instalar.
**NÃO deve:** atualizar sem o usuário ver; baixar de fonte sem assinatura válida; coletar identificador do usuário.

### F-411 · Encerramento (Sair) [MVP]
**Ordem:** parar de aceitar novas conexões → avisar downloads ativos → aguardar até 2 s → cancelar o restante → `flush` do histórico e config → destruir secretos → sair.
**NÃO deve:** perder o último estado do histórico; ficar pendurado; deixar processo residual.
**Aceite:** meta da §0.4; nenhum processo `skipsharer` ou `msedgewebview2` filho sobrando.

---

## 5. Página do celular

### F-501 · Lista [MVP]
Lista com nome, tamanho, ícone/miniatura, busca; atualiza ao reabrir ou por botão (sem WebSocket na V1). Responsiva, funciona offline após carregada para os estáticos. Mesmos temas da UI.
**NÃO deve:** usar `innerHTML`; carregar qualquer recurso externo (CDN, fonte, analytics); exigir JavaScript pesado (sem framework; alvo < 30 KB sem compressão); mostrar caminho.

### F-502 · Baixar [MVP]
Link direto para `/download/{id}`; o navegador cuida do progresso e da retomada. **NÃO deve** reimplementar download em JS (`fetch` + blob), pois estoura RAM do celular.

### F-503 · Mensagens de estado [V1]
Telas claras para: sem autorização ("Escaneie o QR no PC"), link expirado, link já usado, PC pausou, sem rede. Texto único para expirado/usado/inexistente (não vazar qual).

### F-504 · Seleção múltipla [V1]
Selecionar itens e baixar ZIP (F-209). **NÃO deve** montar a lista no cliente a partir de caminhos; só ids.

---

## 6. Upload celular → PC [Futuro, por último]
Não implementar sem documento de ameaça aprovado (T-70). Requisitos mínimos já fixados:
- Desligado por padrão; só aparelho pareado; destino é uma única pasta escolhida pelo usuário.
- O nome do cliente **nunca** vira caminho: nome gerado/sanitizado no servidor; sem subpastas.
- Limite de tamanho por arquivo e cota total; tipos executáveis (`.exe .bat .cmd .ps1 .lnk .msi .js`…) bloqueados ou com confirmação na UI do PC.
- Escrita em temporário e `rename` ao terminar; retomável; integridade verificada.
- **NÃO deve** sobrescrever arquivo existente; escrever fora da pasta; aceitar upload sem aprovação/limite; rodar nada do que foi enviado.

---

## 7. Falhas e interrupções (comportamento esperado)
| Cenário | Esperado |
|---|---|
| Wi-Fi cai no meio do download | Cliente retoma por Range; servidor libera handle em segundos |
| Queda de energia / crash do app | Histórico íntegro (atômico + `.bak`); secretos perdidos por design |
| Arquivo movido, apagado ou editado durante download | Download falha limpo ou usa handle aberto; ETag muda; `If-Range` não remenda versões |
| IP do PC muda | Rebind, novo QR, pareamentos pendentes invalidados |
| PC dorme e acorda | Servidor verifica a interface ao acordar e refaz o bind se preciso |
| Porta ocupada | Próxima porta, aviso na UI |
| JSON corrompido | `.bak` → senão vazio + preserva corrompido + aviso |
| Disco cheio ao gravar | Erro visível, estado em memória preservado, nova tentativa |
| Dois celulares no mesmo arquivo | Streams independentes |
| Celular lento prende conexão | Timeout de inatividade libera recursos |

## 8. Pontos em aberto
Ver `DECISIONS.md > Em aberto` (O-001 … O-011). O agente não decide sozinho nenhum deles.
