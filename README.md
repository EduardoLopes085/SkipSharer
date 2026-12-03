# SkipSharer

**Compartilhe arquivos do Windows com vários aparelhos pela rede local.** Escolha os arquivos no PC e pareie os navegadores com um código de seis dígitos. O SkipSharer continua compartilhando pela bandeja do Windows quando você fecha a janela.

[Rodar no Windows](#rodar-no-windows) · [Primeiro uso](#primeiro-uso) · [Solucionar problemas](#solucionar-problemas) · [Desenvolvimento](#desenvolvimento)

> **Versão de desenvolvimento.** O caminho abaixo compila o aplicativo a partir do código-fonte.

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

1. **Escolha os arquivos.** Na **Biblioteca**, clique em **Adicionar arquivos**. Você pode selecionar vários de uma vez ou acrescentar mais depois. A lista e o estado de publicação são salvos a cada alteração. Use **Verificar arquivos** após mover ou restaurar arquivos no disco. **Remover** tira o item da biblioteca e preserva o arquivo no disco.
2. **Ative a rede local.** Conecte o PC e o outro aparelho à mesma rede. **Iniciar pareamento**, na Biblioteca, usa a seleção automática de rede e a porta padrão `8787` na primeira abertura. Em **Configurações → Rede local**, você pode fixar o endereço ou alterar a porta. As preferências são salvas ao iniciar. No modo automático, o servidor acompanha a mudança de IP. Abra o novo endereço no navegador e pareie nele se necessário.
3. **Pareie cada navegador no primeiro acesso.** Escaneie o QR Code da Biblioteca ou use **Copiar endereço**. O QR abre o endereço ativo do servidor. No navegador do outro aparelho, clique em **Iniciar pareamento** e digite o PIN exibido no PC. O indicador circular mostra a troca a cada dois minutos, e um PIN usado é substituído. O navegador continua pareado após reiniciar o app se usar o mesmo endereço e conservar o cookie. O pareamento pode ser revogado e expira em até um ano.
4. **Baixe ou pause arquivos.** A biblioteca no navegador mostra tipo, tamanho e miniaturas de imagens JPEG, PNG e WebP elegíveis. Navegadores que solicitam a retomada HTTP podem continuar downloads interrompidos. Clique em **Pausar** na linha de um arquivo para ocultá-lo e bloquear novos downloads dele. **Retomar** publica o item de novo.

Para enviar um arquivo a um único destinatário, escolha **Envio secreto** na Biblioteca e envie o **Link exclusivo**. O primeiro navegador a abrir o link ganha acesso ao download. O arquivo fica fora da biblioteca. Você pode cancelar o envio no PC. O convite expira em até dez minutos.

Fechar a janela mantém o servidor na bandeja. Clique no ícone para reabrir a Biblioteca ou use o menu de contexto para **Parar servidor LAN**, abrir **Configurações**, **Reiniciar** ou **Encerrar**. Em **Aparelhos pareados**, use **Revogar** no navegador desejado ou **Revogar acessos** para todos.

## Ativar HTTPS na rede local

1. Tenha uma cadeia de certificados de servidor em PEM e a chave privada PEM correspondente, sem senha. O certificado do servidor deve incluir o IP privado exibido no SkipSharer no campo **Subject Alternative Name**, como entrada de IP.
2. Pare o servidor LAN. Em **Configurações → Segurança da conexão**, clique em **Importar certificado e chave**. Selecione a cadeia com o certificado do servidor primeiro e depois selecione a chave. O SkipSharer guarda uma cópia protegida pela DPAPI no seu perfil do Windows.
3. Confirme que o navegador do aparelho confia na autoridade que emitiu o certificado. Se a autoridade for local, instale apenas o **certificado público da autoridade** nos aparelhos que devem confiar nela. Mantenha a chave privada no PC.
4. Inicie o servidor e abra o endereço `https://` exibido pelo app. A mudança de protocolo revoga os pareamentos existentes. Pareie cada navegador novamente uma vez.

Se o IP mudar, o servidor HTTPS só inicia se o endereço estiver coberto pelo certificado. Para manter um endereço estável, use um IP fixo ou uma reserva DHCP. **Voltar para HTTP**, nessa mesma tela, remove a cópia importada e seleciona o protocolo anterior.

## Solucionar problemas

| Sintoma | O que conferir |
| --- | --- |
| `cargo` ou `npm.cmd` não é reconhecido | Abra um novo PowerShell depois da instalação. Volte aos comandos de verificação dos pré-requisitos. |
| A compilação menciona `link.exe` ou MSVC | Confira se o componente **Desenvolvimento para desktop com C++** foi instalado e se o Rust está usando a toolchain MSVC. |
| O Tauri não encontra `ui/dist/` | Rode `npm.cmd --prefix ui run build` na raiz antes do `cargo run`. |
| O celular não consegue abrir a página | Abra **Problemas para conectar? → Testar conexão no PC**. O teste identifica o endereço ativo, uma porta alternativa e a correspondência do IP com o certificado HTTPS. Depois abra o endereço no celular para conferir a rede, o firewall e a confiança no certificado. |
| O firewall do Windows solicitou acesso | Quando a rede for confiável, permita o SkipSharer somente no perfil **Privado**, mantendo o firewall ativo. |
| O navegador pede um link novo | Gere outro link no PC se o anterior expirou, já foi usado ou o servidor foi reiniciado. |
| A página abre, mas o arquivo não aparece | Confirme que o item está como **Compartilhando** no PC, ainda existe no disco e depois toque em **Atualizar**. |

## Desenvolvimento

| Diretório | Responsabilidade |
| --- | --- |
| [`crates/core/`](crates/core/) | Regras de disponibilidade e validação de arquivos. |
| [`crates/server/`](crates/server/) | Catálogo persistente, pareamento, miniaturas e servidor HTTP da LAN com axum e Tokio. |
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

### Medição inicial no Windows

Com o app encerrado, rode a medição de abertura e ociosidade. Use um perfil de teste para comparar builds com o mesmo histórico e sem downloads ativos.

```powershell
.\scripts\measure-desktop.ps1 -Executable .\target\debug\skipsharer.exe
```

O JSON mostra o tempo até a janela ser detectada, CPU normalizada pelos processadores lógicos e memória do processo e dos filhos com a janela aberta e na bandeja. O tempo de detecção da janela é uma aproximação de abertura. O total de memória residente pode contar páginas compartilhadas mais de uma vez. Compare builds equivalentes no mesmo computador e repita a amostragem. [Medição do working set](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.workingset64)

## Segurança e contribuição

O modo **HTTPS** protege o tráfego e envia as credenciais em cookies `Secure`. O modo **HTTP** continua disponível para redes confiáveis e deixa o tráfego exposto à interceptação. O app guarda somente verificadores das credenciais, protegidos pelo perfil Windows. [Política de segurança e reporte privado](SECURITY.md)

Leia as orientações antes de abrir um pull request. O escopo, o design e o processo de distribuição têm documentação própria. A licença do SkipSharer segue em aberto em O-004. [Como contribuir](CONTRIBUTING.md) · [Especificação do produto](FEATURES.md) · [Design](DESIGN.md) · [CI/CD](docs/CI-CD.md) · [Decisões do projeto](DECISIONS.md#em-aberto-decidir-antes-de-implementar-o-item-indicado)
