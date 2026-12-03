# Contexto do SkipSharer

SkipSharer compartilha arquivos escolhidos no PC com um navegador na LAN. A primeira plataforma é Windows. A especificação está em [FEATURES.md](../FEATURES.md), as decisões em [DECISIONS.md](../DECISIONS.md) e as invariantes em [SECURITY.md](../SECURITY.md).

A CI compartilha a verificação local de `just check` e ativa os gates de Rust e npm quando seus manifests e lockfiles existem. A entrega Windows gera um rascunho revisável no GitHub Releases. [CI e entrega](CI-CD.md)

O `deny.toml` permite MPL-2.0 para crates específicos da árvore do Tauri. Os avisos da versão indicam o código-fonte dos componentes MPL-2.0 distribuídos. [Preparar uma versão](CI-CD.md#preparar-uma-versão-para-windows)

O primeiro membro do workspace é `skipsharer-core` em `crates/core/`. A biblioteca modela o estado de disponibilidade do item e deixa a revalidação no disco para a camada de acesso a arquivos.

No Windows, `ShareablePath` verifica o tipo e o destino canônico no próprio handle usado para leitura. `skipsharer-server` oferece biblioteca e ciclo de vida locais e expõe apenas pareamento, listagem e download por HTTP.

O PIN e o link de pareamento resgatam o mesmo convite. O envio secreto usa um cookie separado e fica fora da biblioteca.

`src-tauri/` conecta a biblioteca e o servidor ao desktop por IPC. O catálogo e os verificadores de pareamento são salvos separadamente no perfil Windows. O servidor incorpora os recursos locais de `web/`.

O desktop guarda apenas a opção visual de tema no armazenamento local do WebView. A opção Sistema acompanha o esquema de cores do Windows.

A configuração LAN é persistida no perfil Windows. O modo automático reavalia o IP enquanto o servidor estiver habilitado. Os downloads comuns aceitam um intervalo HTTP por requisição.
