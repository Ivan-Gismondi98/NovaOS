# Carattere del terminale

Noto Sans Mono 2.015, licenza OFL 1.1 (`OFL.txt`), da `notofonts/notofonts.github.io`, file `fonts/NotoSansMono/unhinted/slim-variable-ttf/NotoSansMono[wght].ttf` (SHA-256 `45ed58420a5e54f738c835ab136f2028d6c3839cc3cb3b3b5b34188fb3fbf856`).

Il punto di partenza di `NotoSansMono.ttf` è un sottoinsieme creato con fontTools: lettere latine, greche e cirilliche, simboli, frecce e cornici. Conserva l'asse del peso.

```text
pyftsubset NotoSansMono[wght].ttf --layout-features='' --name-IDs='*' --output-file=NotoSansMono.ttf \
  --unicodes=U+0020-024F,U+0300-036F,U+0370-03FF,U+0400-045F,U+1E00-1EFF,U+2000-206F,U+2070-209F,U+20A0-20BF,U+2100-214F,U+2190-21FF,U+2200-22FF,U+2300-23FF,U+2500-25FF,U+2600-27BF,U+FFFD
```

## Simboli aggiunti

Molti programmi da terminale usano simboli che Noto Sans Mono non ha, come `❯`, `⏵`, `✳` e i punti Braille. `simboli.py` ne aggiunge circa 1200, riducendo a una casella quelli più larghi. Hanno un solo peso.

| Carattere | Versione | SHA-256 del file `Regular.ttf` |
|---|---|---|
| Noto Sans Symbols 2 | 2.008 | `c4a0a80f0041ce4be81e2478faad22776d23edb98ae3f0d19bd37044820ecf9d` |
| Noto Sans Symbols | 2.003 | `6eea9cb4cd39269ea9f95ba5c2735f80ae74049dfc9e1a7c932a5cfc8f0c3030` |

Entrambi vengono da [notofonts/symbols](https://github.com/notofonts/symbols), con licenza OFL 1.1: «Copyright 2022 The Noto Project Authors (https://github.com/notofonts/symbols)».

```text
python3 simboli.py NotoSansMono.ttf NotoSansSymbols2-Regular.ttf NotoSansSymbols-Regular.ttf
```
