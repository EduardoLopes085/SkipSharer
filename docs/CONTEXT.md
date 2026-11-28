# Contexto do SkipSharer

SkipSharer compartilha arquivos escolhidos no PC com um navegador na LAN. A primeira plataforma é Windows. A especificação está em [FEATURES.md](../FEATURES.md), as decisões em [DECISIONS.md](../DECISIONS.md) e as invariantes em [SECURITY.md](../SECURITY.md).

A CI compartilha a verificação local de `just check` e ativa os gates de Rust e npm quando seus manifests e lockfiles existem. A entrega Windows gera um rascunho revisável no GitHub Releases. [CI e entrega](CI-CD.md)
