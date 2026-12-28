# Carattere dell'interfaccia

Noto Sans, licenza OFL 1.1 (`OFL.txt`), dal pacchetto npm `@fontsource-variable/noto-sans` 6.0.0, sottoinsieme latino. `NotoSans-latin.ttf` è la conversione da WOFF2 con fontTools e conserva gli assi del peso e della larghezza.

`NotoSans-latin-ext.ttf`, `NotoSans-greek.ttf` e `NotoSans-cyrillic.ttf` vengono dallo stesso pacchetto, file `noto-sans-…-standard-normal.woff2`. Con fontTools 4.69.1 ogni file è stato ridotto con `subset` ai caratteri indicati e portato alla larghezza dell'87,5% con `instancer`. Conservano l'asse del peso.

```text
latin-ext  U+0100-024F,0259,02BC,1E02-1E03,1E0A-1E0B,1E1E-1E1F,1E40-1E41,1E56-1E57,1E60-1E61,1E6A-1E6B,1E80-1E85,1E9E,1EF2-1EF3,20A0-20BF,2113,2116
greek      U+0370-03FF
cyrillic   U+0400-045F,0490-0491,04B0-04B1,2116
funzioni   kern,mark,mkmk,ccmp,locl,calt
```

`NotoSans-hebrew.ttf` (3.001, licenza in `OFL-hebrew.txt`) e `NotoSans-arabic.ttf` (2.012, licenza in `OFL-arabic.txt`) vengono dal repository `google/fonts`, cartelle `ofl/notosanshebrew` e `ofl/notosansarabic`, scaricati il 28 dicembre 2026. Hanno la stessa riduzione, con in più le funzioni che uniscono le lettere arabe.

```text
hebrew     U+0590-05FF,20AA,200C-200F,FB1D-FB4F
arabic     U+0600-06FF,200C-200F
funzioni   kern,mark,mkmk,ccmp,locl,calt,init,medi,fina,isol,rlig,liga
origine    7ef36a2c3593758cdb622e1bdef4f84523e92fbc3ccc667438dd80ff54c2de88  NotoSansHebrew[wdth,wght].ttf
           63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e  NotoSansArabic[wdth,wght].ttf
```
