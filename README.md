# SkipSharer

Aplicativo desktop em desenvolvimento para compartilhar arquivos escolhidos no PC com o navegador do celular pela rede local. A primeira plataforma é Windows. O projeto está na fase de especificação e infraestrutura.

## Desenvolvimento

No PowerShell, a partir da raiz do repositório, execute `just check` com o `just` instalado. Enquanto os manifests do aplicativo estiverem ausentes, o comando informa quais verificações estão pendentes. O GitHub Actions já pode validar os workflows.

- [Como contribuir e abrir um pull request](CONTRIBUTING.md)
- [Como funciona a CI e como preparar uma versão](docs/CI-CD.md)
- [Escopo e critérios de aceite do aplicativo](FEATURES.md)
- [Regras de segurança e canal de reporte privado](SECURITY.md)
- [Decisões técnicas e pontos em aberto](DECISIONS.md)

O tráfego do aplicativo na LAN está previsto para usar HTTP sem TLS. Use redes confiáveis, pois quem puder observar o tráfego pode ler os arquivos transferidos. A licença do projeto está em discussão em [O-004](DECISIONS.md#em-aberto-decidir-antes-de-implementar-o-item-indicado).
