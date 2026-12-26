# Mockup

**Immagini statiche, non schermate del sistema.** Nessuna delle funzioni mostrate è implementata. I dati sono segnaposto e ogni immagine riporta l'etichetta "Mockup statico".

A sinistra il riferimento, a destra il mockup.

## NOVA Pure

![Confronto NOVA Pure](confronto-pure.jpg)

## NOVA Cosmic

![Confronto NOVA Cosmic](confronto-cosmic.jpg)

## NOVA Deep Blue

![Confronto NOVA Deep Blue](confronto-deep-blue.jpg)

## File

Per ogni tema: `*-1920x1080.jpg` (scala 125%), `*-1366x768.jpg` (scala 100%), `*-testo-200.jpg` (testo al 200%). Lo script produce anche la versione 3840×2160, controllata ma non archiviata per le dimensioni. Lo script scrive PNG; con gli sfondi definitivi si archiviano in JPEG per contenere il peso.

## Rigenerare

```sh
NOVA_FONT=<Noto Sans variabile> node scripts/design/mockup/genera.mjs <cartella>
```

Servono Playwright con Chromium e Noto Sans: versioni e licenze sono nel [registro degli strumenti](../../development/strumenti.md). HTML e CSS servono solo a disegnare le immagini e non anticipano la tecnologia dell'interfaccia. Lo script segnala i contenuti che escono dai riquadri.

## Differenze volute dai riferimenti

- Sfondi originali al posto delle fotografie.
- Nomi delle applicazioni della famiglia Rusty, come stabilito nella REV15.
- Nessun nome, foto, dato hardware o messaggio "Sistema protetto": sarebbero funzioni simulate.
- In Cosmic solo il dock laterale: il riferimento mostra anche quello in basso.
- Motto assente e voci di menu uguali nei tre temi.
- Una sola geometria delle icone; il browser non usa più la bussola.
- Alcuni pannelli del launcher (progetti recenti, profilo) non sono ancora disegnati.
