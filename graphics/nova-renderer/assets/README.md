# Carattere dell'interfaccia

Noto Sans, licenza OFL 1.1 (`OFL.txt`), dal pacchetto npm `@fontsource-variable/noto-sans` 6.0.0, sottoinsieme latino. `NotoSans-latin.ttf` è la conversione da WOFF2 con fontTools e conserva gli assi del peso e della larghezza.

`NotoSans-latin-ext.ttf`, `NotoSans-greek.ttf` e `NotoSans-cyrillic.ttf` vengono dallo stesso pacchetto, file `noto-sans-…-standard-normal.woff2`. Con fontTools 4.69.1 ogni file è stato ridotto con `subset` ai caratteri indicati e portato alla larghezza dell'87,5% con `instancer`. Conservano l'asse del peso.

```text
latin-ext  U+0100-024F,0259,02BC,1E02-1E03,1E0A-1E0B,1E1E-1E1F,1E40-1E41,1E56-1E57,1E60-1E61,1E6A-1E6B,1E80-1E85,1E9E,1EF2-1EF3,20A0-20BF,2113,2116
greek      U+0370-03FF
cyrillic   U+0400-045F,0490-0491,04B0-04B1,2116
funzioni   kern,mark,mkmk,ccmp,locl,calt
```
