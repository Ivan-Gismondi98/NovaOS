# Mockup

**Immagini statiche, non schermate del sistema.** Nessuna delle funzioni mostrate è implementata. I dati sono segnaposto e ogni immagine riporta l'etichetta "Mockup statico".

A sinistra il riferimento, a destra il mockup.

## NOVA Pure

![Confronto NOVA Pure](confronto-pure.png)

## NOVA Cosmic

![Confronto NOVA Cosmic](confronto-cosmic.png)

## NOVA Deep Blue

![Confronto NOVA Deep Blue](confronto-deep-blue.png)

## File

Per ogni tema: `*-1920x1080.png` (scala 125%), `*-1366x768.png` (scala 100%), `*-testo-200.png` (testo al 200%). Lo script produce anche la versione 3840×2160, controllata ma non archiviata per le dimensioni.

## Rigenerare

```sh
NOVA_FONT=<Noto Sans variabile> node scripts/design/mockup/genera.mjs <cartella>
```

Servono Playwright con Chromium e Noto Sans: versioni e licenze sono nel [registro degli strumenti](../../development/strumenti.md). HTML e CSS servono solo a disegnare le immagini e non anticipano la tecnologia dell'interfaccia. Lo script segnala i contenuti che escono dai riquadri.

## Differenze volute dai riferimenti

- Sfondi provvisori al posto delle fotografie.
- Nessun nome, foto, dato hardware o messaggio "Sistema protetto": sarebbero funzioni simulate.
- Motto assente e voci di menu uguali nei tre temi.
- Una sola geometria delle icone; il browser non usa più la bussola.
- Alcuni pannelli del launcher (progetti recenti, profilo) non sono ancora disegnati.
