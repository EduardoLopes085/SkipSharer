---
name: SkipSharer
description: Biblioteca de arquivos e conexão pela rede local
colors:
  primary: "#244eb0"
  primary-hover: "#193f94"
  ink: "#17263c"
  secondary-text: "#4b5c75"
  workspace: "#f7f8fb"
  surface: "#ffffff"
  border: "#dde3ee"
  network-panel: "#edf2fc"
  control-border: "#bac9e2"
  input-border: "#b8c5d9"
  focus: "#315cc7"
  selection: "#c9d9ff"
typography:
  body:
    fontFamily: "Segoe UI Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "1rem"
    lineHeight: 1.5
  compact-heading:
    fontSize: "1.55rem"
  wide-heading:
    fontSize: "2.2rem"
  supporting:
    fontSize: "0.875rem"
rounded:
  control: "7px"
  panel: "12px"
  brand-tile: "6px"
  brand-stroke: "2px"
spacing:
  panel-gap: "20px"
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.surface}"
    rounded: "{rounded.control}"
---

## Overview

A biblioteca concentra o trabalho do PC. A conexão fica ao lado da lista no desktop. A página móvel mantém nome do arquivo, tamanho e download em cada linha.

## Colors

O azul identifica ações e foco. A conexão tem uma superfície azul clara. O status de compartilhamento aparece em texto junto ao controle.

No desktop, `ui/src/themes.css` define papéis de cor para Sistema, Claro, Escuro, Oceano, Floresta e Ameixa. Sistema segue a aparência do Windows. As prévias usam a mesma paleta da aplicação.

## Typography

Use a tipografia de sistema para leitura rápida. Números de tamanho têm algarismos tabulares. O endereço da LAN usa monoespaçada.

## Layout

A navegação do desktop passa da lateral para o topo em janelas estreitas, e a conexão passa para baixo da biblioteca. A página móvel tem coluna única e alvos de 44 px ou maiores.

## Components

O ícone de dois documentos é geometria original do projeto. A interface desenha a marca com CSS, e o ícone da bandeja em `src-tauri/icons/icon.ico` é uma versão raster gerada por código com a mesma paleta.

## Motion

A troca de tema faz uma dissolução de 210 ms. A navegação, o aparecimento do link e os avisos usam opacidade e um deslocamento de 4 px. O indicador de rede anima uma vez ao conectar. A preferência por movimento reduzido desativa as transições.
