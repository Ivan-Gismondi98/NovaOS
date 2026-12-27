# 0164 — Creazione della chiavetta avviabile

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** Fase 15 della roadmap; decisioni [0079](0079-installazione-su-disco.md) e [0160](0160-avvio-da-chiavetta.md)

## Contesto

Il sistema può partire da una chiavetta, ma nessun comando la preparava.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Risultato | **Un file da copiare** | Lo strumento di sviluppo non può cancellare per errore un disco vero |
| | Scrittura diretta sulla chiavetta | Più comoda, ma richiede privilegi e una scelta del disco senza errori |
| Preparazione | **Lo stesso programma dell'installazione** | Le partizioni sono quelle di un disco installato, già provate |
| Dimensione | **7 GiB, modificabile** | Entra in una chiavetta da 8 GB. Le partizioni del sistema sono più piccole di quelle di un computer |
| | 18 GB, come un'installazione | Esclude molte chiavette e rende lenta la copia |
| Identificatori | **Casuali a ogni creazione** | Due chiavette nello stesso computer restano distinte |

## Decisione

`cargo nova usb` crea il file e `cargo nova desktop --usb` lo prova in QEMU, come descritto in [Avvio da una chiavetta](../boot/avvio-da-chiavetta.md).

## Conseguenze

- Lo spazio della chiavetta oltre la dimensione del file resta inutilizzato.
- Il sistema è firmato con la chiave di prova del repository: queste chiavette servono solo allo sviluppo e non si distribuiscono.
- Copiare il file su una chiavetta vera, e avviarci un computer vero, richiede un'autorizzazione esplicita.

## Verifica

Scenario `portatile` in QEMU.
