# Primeiro crate Rust

- Criar o workspace Cargo e o crate `skipsharer-core`, sem dependências externas.
- Modelar a parte de F-105 que distingue itens ativos dos ausentes na seleção para listagem. O estado é fornecido pelo chamador. A revalidação do arquivo será implementada com o acesso ao disco.
- Cobrir os dois estados com testes e herdar os lints de S-902 no workspace.
- Verificar o crate no Windows com `just check`, compilar o perfil de release e testar a auditoria já configurada na CI.
