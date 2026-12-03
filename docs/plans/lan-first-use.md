# Primeiro acesso e medições no Windows

- Mostrar o endereço efetivo do servidor e uma ação para copiá-lo. Usar QR local para o endereço, preservando o PIN de uso único.
- Diagnosticar o estado do servidor, porta alternativa, IP candidato e correspondência do certificado. O teste de alcance abre uma conexão TCP curta somente no endereço do próprio listener.
- Medir tempo até detectar a janela, CPU e memória do processo e filhos em primeiro plano e na bandeja, em uma instância de teste.

| Fronteira | Controle |
| --- | --- |
| IPC de diagnóstico | Aceita apenas comando local e consulta o endereço vindo do servidor. A prova TCP tem prazo e não aceita alvo enviado pela interface. |
| HTTPS | A verificação local só compara o IP do certificado. A interface informa que a confiança do navegador e o firewall precisam ser validados no outro aparelho. |
| Conexão compartilhada | Copiar e escanear o endereço público da biblioteca preserva a exigência de PIN. |
| Medição | Usar perfil isolado para a validação e encerrar apenas o processo iniciado pelo script. |
