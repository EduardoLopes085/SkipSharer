# SkipSharer

**Compartilhe arquivos do Windows com vários aparelhos pela rede local.** Escolha os arquivos no PC e pareie os navegadores com um código de seis dígitos. O SkipSharer continua compartilhando pela bandeja do Windows quando você fecha a janela.

[Rodar no Windows](#rodar-no-windows) · [Primeiro uso](#primeiro-uso) · [Solucionar problemas](#solucionar-problemas) · [Desenvolvimento](#desenvolvimento)

> **Versão de desenvolvimento.** O caminho abaixo compila o aplicativo a partir do código-fonte. A biblioteca fica em memória durante a execução, e a retomada de downloads ainda está em desenvolvimento.

![Janela do SkipSharer no Windows com a biblioteca, a ação Adicionar arquivos e o painel Conectar celular.](docs/images/skipsharer-desktop.png)

<details>
<summary>Ver a página de download no celular</summary>

<img src="docs/images/skipsharer-mobile.png" alt="Página móvel do SkipSharer com busca e um arquivo de teste disponível para download." width="340" />

Captura com um arquivo de teste.

</details>

## Rodar no Windows

### 1. Instale os pré-requisitos

| Ferramenta | Para que serve |
| --- | --- |
| **Rust estável com MSVC** | O `rustup` instala o compilador e o `cargo`, que compila o aplicativo. [Instalar Rust](https://rust-lang.org/tools/install/) |
| **Microsoft C++ Build Tools** | No instalador, selecione **Desenvolvimento para desktop com C++**. [Pré-requisitos do Tauri no Windows](https://v2.tauri.app/start/prerequisites/#windows) |
| **Microsoft Edge WebView2 Runtime** | Renderiza a janela desktop. Confira o guia do Tauri se o runtime estiver ausente. [WebView2 no Windows](https://v2.tauri.app/start/prerequisites/#webview2) |
| **Node.js 24 com npm** | Compila a interface React. É a versão usada na CI do projeto. [Baixar Node.js](https://nodejs.org/en/download) |

Abra um novo PowerShell depois da instalação e confira se as ferramentas respondem.

```powershell
rustc --version
cargo --version
node --version
npm.cmd --version
```

### 2. Compile e abra o aplicativo

Abra o PowerShell na pasta que contém este `README.md`, o `Cargo.toml` e `ui/package-lock.json`. Execute os comandos em ordem.

```powershell
npm.cmd --prefix ui ci --ignore-scripts
npm.cmd --prefix ui run build
cargo run --locked -p skipsharer-desktop
```

O primeiro comando instala as dependências da interface a partir do lockfile. O segundo gera `ui/dist/`. O Cargo compila o executável e abre a janela do SkipSharer. A primeira compilação pode demorar enquanto as dependências são baixadas e compiladas.

## Primeiro uso

1. **Escolha os arquivos.** Na **Biblioteca**, clique em **Adicionar arquivos**. Você pode selecionar vários de uma vez ou acrescentar mais depois. Os novos arquivos aparecem nos navegadores que já foram pareados. **Remover** tira o item da biblioteca e preserva o arquivo no disco.
2. **Ative a rede local.** Conecte o PC e o celular à mesma rede. Em **Configurações**, confira o IPv4 preenchido automaticamente e a porta padrão `8787`. Você pode editar os dois antes de clicar em **Iniciar compartilhamento**. Se o IP ficar vazio, clique em **Detectar IP** ou consulte o **Endereço IPv4** do adaptador em uso com `ipconfig`.
3. **Pareie cada aparelho.** No painel **Parear aparelho**, clique em **Gerar código**. Abra o endereço exibido no navegador do outro aparelho e digite o código de seis dígitos em até **2 minutos**. Cada código vale uma vez. Gere outro para cada navegador novo. **Usar o link de pareamento** oferece um atalho para copiar e enviar.
4. **Baixe ou pause arquivos.** Os aparelhos pareados podem baixar arquivos ao mesmo tempo. Clique em **Pausar** na linha de um arquivo para ocultá-lo da lista e bloquear novos downloads dele. **Retomar** o disponibiliza de novo. A página aberta atualiza a lista automaticamente.

Para enviar um arquivo a um único destinatário, escolha **Envio secreto** na Biblioteca e envie o **Link exclusivo**. O primeiro navegador a abrir o link ganha acesso ao download. O arquivo fica fora da biblioteca. Você pode cancelar o envio no PC. O convite expira em até dez minutos.

Fechar a janela mantém o servidor na bandeja. Clique no ícone para reabrir a Biblioteca ou use o menu de contexto para **Parar servidor LAN**, abrir **Configurações**, **Reiniciar** ou **Encerrar**. Use **Revogar acessos** no painel de pareamento para desconectar os navegadores da biblioteca.

## Solucionar problemas

| Sintoma | O que conferir |
| --- | --- |
| `cargo` ou `npm.cmd` não é reconhecido | Abra um novo PowerShell depois da instalação. Volte aos comandos de verificação dos pré-requisitos. |
| A compilação menciona `link.exe` ou MSVC | Confira se o componente **Desenvolvimento para desktop com C++** foi instalado e se o Rust está usando a toolchain MSVC. |
| O Tauri não encontra `ui/dist/` | Rode `npm.cmd --prefix ui run build` na raiz antes do `cargo run`. |
| O celular não consegue abrir a página | Confira **LAN ativa**, o IPv4 e a porta mostrados no desktop e se ambos os aparelhos estão na mesma rede. O endereço precisa apontar para o PC. No celular, `localhost` aponta para o próprio aparelho. |
| O firewall do Windows solicitou acesso | Quando a rede for confiável, permita o SkipSharer somente no perfil **Privado**, mantendo o firewall ativo. |
| O navegador pede um link novo | Gere outro link no PC se o anterior expirou, já foi usado ou o servidor foi reiniciado. |
| A página abre, mas o arquivo não aparece | Confirme que o item está como **Compartilhando** no PC, ainda existe no disco e depois toque em **Atualizar**. |

## Desenvolvimento

| Diretório | Responsabilidade |
| --- | --- |
| [`crates/core/`](crates/core/) | Regras de disponibilidade e validação de arquivos. |
| [`crates/server/`](crates/server/) | Biblioteca em memória, pareamento e servidor HTTP da LAN com axum e Tokio. |
| [`crates/windows-file/`](crates/windows-file/) | Consulta ao destino real de um arquivo pelo handle no Windows. |
| [`src-tauri/`](src-tauri/) | Janela, bandeja e comunicação local entre a interface e o Rust por IPC. |
| [`ui/`](ui/) | Interface desktop com React, TypeScript e Vite. |
| [`web/`](web/) | Página móvel em HTML, CSS e JavaScript, incorporada ao servidor. |

Com [`just`](https://github.com/casey/just#installation) instalado, `just check` roda formatação, Clippy, testes Rust, lint, verificação de tipos e build da interface. Para testar apenas uma parte do workspace, use o nome do pacote.

```powershell
just check
cargo test -p skipsharer-core --locked
cargo test -p skipsharer-server --locked
```

Para testar somente a abertura de um arquivo no Windows, use o utilitário de inspeção.

```powershell
cargo run --locked -p skipsharer-core --bin skipsharer-inspect -- (Resolve-Path .\README.md).Path
```

## Segurança e contribuição

O tráfego entre o PC e o navegador usa **HTTP sem criptografia**. Use redes locais confiáveis e envie códigos e links exclusivos somente aos destinatários. A administração de arquivos fica no desktop, e o navegador pareado recebe somente os dados necessários para listar e baixar. [Política de segurança e reporte privado](SECURITY.md)

Leia as orientações antes de abrir um pull request. O escopo, o design e o processo de distribuição têm documentação própria. A licença do SkipSharer segue em aberto em O-004. [Como contribuir](CONTRIBUTING.md) · [Especificação do produto](FEATURES.md) · [Design](DESIGN.md) · [CI/CD](docs/CI-CD.md) · [Decisões do projeto](DECISIONS.md#em-aberto-decidir-antes-de-implementar-o-item-indicado)
