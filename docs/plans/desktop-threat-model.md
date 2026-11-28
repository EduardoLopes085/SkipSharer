# Fronteiras de confiança do desktop Windows

O WebView carrega os recursos empacotados da interface. Os comandos IPC acessam o estado da biblioteca e do listener dentro do processo. O servidor oferece somente as rotas públicas previstas no modelo da LAN.

| Ameaça | Controle e verificação |
| --- | --- |
| Conteúdo remoto assume controle do IPC | Empacotar os recursos, restringir navegação à origem local e aplicar a CSP de S-802. Sem permissões para conteúdo remoto. |
| Comando aceita caminho forjado ou expõe dados locais | Abrir o seletor pelo próprio Rust, validar arquivos no núcleo e devolver DTOs sem caminho. Validar UUID, IP e porta nos comandos. |
| Dois comandos de controle iniciam listeners concorrentes | Serializar início e parada e usar apenas IP privado. A pausa encerra o listener. A janela pode ser destruída enquanto o estado segue gerenciado pelo aplicativo. |
| Link de pareamento registrado em arquivo ou diagnóstico | Devolver o link ao desktop por IPC para exibição e cópia. Manter a sessão somente em memória. |
