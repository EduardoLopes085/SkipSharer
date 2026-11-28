# Modelo de ameaças da validação de caminhos no Windows

## Escopo e premissas

Esta etapa de F-102 permite ao usuário inspecionar, pelo terminal do Windows, um caminho indicado manualmente. Seletor, histórico e pastas observadas são fontes previstas em F-102, F-104 e F-107. O servidor LAN receberá somente IDs, conforme S-401. O núcleo protege a confidencialidade dos arquivos e do histórico e a disponibilidade do aplicativo.

```mermaid
flowchart LR
    A[Comando local] -->|caminho| B[Validação sintática]
    B -->|candidato| C[Abertura no Windows]
    C -->|metadados do handle| D[Resultado local]
```

## Riscos e controles

| ID | Risco | Prioridade | Controle e prova |
| --- | --- | --- | --- |
| TM-001 | Um caminho relativo ou componente de navegação muda o alvo que o usuário esperava compartilhar. | Alta. A entrada pode vir do histórico editável. | Validar raiz e componentes crus antes da normalização. Testar caminhos relativos e componentes `.` e `..`. |
| TM-002 | Namespaces alternativos podem direcionar uma operação a um dispositivo, compartilhamento remoto ou fluxo alternativo. | Alta. A abertura poderia acessar dados fora do arquivo escolhido ou bloquear. | Restringir a sintaxe a caminho absoluto com letra de unidade e testar UNC, dispositivos, nomes reservados e ADS. |
| TM-003 | A normalização de caracteres e componentes pode mudar o alvo, e o caminho bruto pode expor dados em erros. | Média. Depende da interpretação pelo Windows ou de exposição de diagnóstico. | Verificar componentes antes da normalização, devolver motivos sem incluir o caminho e testar Unicode, caracteres inválidos e finais ambíguos. |
| TM-004 | Unidade mapeada, junction, symlink ou troca após a validação pode mudar o destino real. | Alta para compartilhamento. A sintaxe aceita não prova a identidade do arquivo. | A inspeção manual abre em leitura com proteção contra impersonação, rejeita reparse points no último componente e consulta metadados no handle aberto. Canonicaliza e valida o caminho resolvido como verificação adicional. Para download, ainda é necessário vincular o destino canônico ao mesmo handle e aplicar as restrições para itens observados. |

## Plano e aceite

- Escrever testes de aceitação e rejeição antes da implementação.
- Validar a sintaxe antes de acessar o disco. Abrir sem permissão de escrita e obter o tamanho do handle já aberto. Informar apenas tamanho ou motivo da recusa, sem imprimir o caminho.
- Testar arquivo comum, pasta, arquivo ausente, rejeição de sintaxe, comando completo e renomeação enquanto o arquivo está aberto. Rodar `just check` no Windows.

Referências para a revisão das regras de sintaxe. [Namespaces e nomes reservados do Windows](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file) · [Fluxos de arquivos](https://learn.microsoft.com/en-us/windows/win32/fileio/file-streams) · [Normalização de componentes em Rust](https://doc.rust-lang.org/std/path/struct.Path.html)
