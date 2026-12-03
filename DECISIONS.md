# DECISIONS.md — registro de decisões (ADR curto)

Formato: `D-nnn · status · decisão · por quê · consequência`. Não reescreva decisões antigas: crie uma nova que a substitui.

## Aceitas

**D-001 · Rust como linguagem do backend.** Meta de RAM/CPU/inicialização e segurança de memória. Custo: curva de aprendizado; compensado por agente Codex + testes.

**D-002 · Tauri 2 + React/Vite/TS para a UI.** WebView2 do sistema (sem Chromium embutido), instalador pequeno, UI bonita e animada. Alternativa descartada: Electron (RAM), UI nativa pura em Rust (custo de UI bonita).

**D-003 · Servidor axum no mesmo processo; UI por IPC.** Elimina listener administrativo e sidecar. Superfície de ataque = só a rota pública de leitura.

**D-004 · Página do celular em HTML/CSS/JS puro embutida no binário.** Zero build, zero CDN, carrega rápido em qualquer celular.

**D-005 · Histórico em JSON atrás do trait `HistoryStore`.** Simples e suficiente; troca por SQLite sem tocar no resto se crescer. Escrita atômica + `.bak`.

**D-006 · Servir somente por UUID; caminho nunca sai do app.** Evita path traversal por construção.

**D-007 · Secreto só em memória, consumo no fim da entrega.** Sem rastro em disco; interrupção não "queima" o link do aparelho legítimo.

**D-008 · Duplicata nível 1 (caminho normalizado).** Hash de conteúdo fica para depois (F-110).

**D-009 · Nome do projeto: SkipSharer.**

**D-010 · Versões de dependências fixadas só após verificar no crates.io/`cargo add`.** Observado: axum 0.8.9, tauri 2.12.7 (nov/2026). Não confiar em versões escritas aqui.

**D-011 · Sem React Compiler por ora; ESLint + Prettier; shadcn/ui com temas por variáveis CSS (claro, escuro, oceano), compartilhados com a página do celular.**

**D-012 · Windows primeiro; Linux depois.** Mantenha código de plataforma em módulos `cfg`.

**D-013 · Docs para o agente: `AGENTS.md` curto na raiz + `AGENTS.md` aninhados + docs sob demanda.** Reduz tokens (carregar só o necessário).

**D-014 · Pareamento inicial por convite local de uso único.** O PIN e o link resgatam o mesmo convite. O navegador recebe um cookie revogável com validade de um ano. O PC salva somente o verificador SHA-256 sob proteção DPAPI no perfil Windows.

**D-015 · Tauri 2 e React para a primeira interface desktop.** O usuário aprovou a stack para Windows e a implementação direta em código. Medições de abertura e RAM seguem os critérios de `FEATURES.md`.

**D-016 · HTTPS local opcional via Rustls.** O desktop importa PEM e protege a chave com DPAPI. O navegador exige uma cadeia confiável e o IP no SAN. A mudança de protocolo invalida os pareamentos persistidos.

## Em aberto (decidir antes de implementar o item indicado)

- **O-001 · Range:** usar `tower-http::ServeFile` (se suportar Range/If-Range corretamente) ou implementação própria em `range.rs`? **Fazer um spike com testes** (F-204) antes. Hipótese: própria, por causa de ETag customizado, cookie de dispositivo e secreto.
- **O-004 · Licença:** MIT vs Apache-2.0 (ou dupla).
- **O-005 · Assinatura de código do Windows** (SmartScreen).
- **O-006 · `panic = abort` vs `unwind`** em release (depende de `CatchPanicLayer`; S-906).
- **O-007 · Comportamento quando o arquivo some:** marcar ausente (padrão proposto) vs remover automaticamente.
- **O-008 · mDNS (`skipsharer.local`)** — F-211.
- **O-009 · Thumbnails de vídeo:** exigir FFmpeg do usuário, embutir, ou pular na V1.
- **O-010 · Chaves de configuração do Codex** (timeouts de ferramenta, MCP rust-analyzer, hooks) variam por versão: **verificar na documentação atual** antes de adotar.
