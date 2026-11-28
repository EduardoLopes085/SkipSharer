# SkipSharer

Aplicativo desktop em desenvolvimento para compartilhar arquivos escolhidos no PC com o navegador do celular pela rede local. A primeira plataforma é Windows. O núcleo Rust já compila e roda testes.

## Desenvolvimento

Para experimentar o primeiro comando do SkipSharer, abra o PowerShell na raiz e inspecione este README. O comando verifica se o Windows consegue abrir o arquivo para leitura e mostra seu tamanho em bytes. Você também pode passar o caminho absoluto de outro arquivo entre aspas.

```powershell
cargo run --locked -p skipsharer-core --bin skipsharer-inspect -- (Resolve-Path .\README.md).Path
```

A inspeção é local. O compartilhamento com o navegador do celular ainda está em desenvolvimento.

No PowerShell, a partir da raiz do repositório, rode os primeiros testes com o Cargo, a ferramenta de compilação e testes do Rust.

```powershell
cargo test -p skipsharer-core --locked
```

O `Cargo.toml` da raiz reúne os pacotes do projeto em um workspace. O primeiro pacote, `skipsharer-core`, fica em `crates/core/`. Ele define como o núcleo distingue itens ativos de ausentes na seleção para a lista do celular. Com o `just` instalado, `just check` também confere a formatação e roda o Clippy, o analisador de código Rust.

- [Como contribuir e abrir um pull request](CONTRIBUTING.md)
- [Como funciona a CI e como preparar uma versão](docs/CI-CD.md)
- [Escopo e critérios de aceite do aplicativo](FEATURES.md)
- [Regras de segurança e canal de reporte privado](SECURITY.md)
- [Decisões técnicas e pontos em aberto](DECISIONS.md)

O tráfego do aplicativo na LAN está previsto para usar HTTP sem TLS. Use redes confiáveis, pois quem puder observar o tráfego pode ler os arquivos transferidos. A licença do projeto está em discussão em [O-004](DECISIONS.md#em-aberto-decidir-antes-de-implementar-o-item-indicado).
