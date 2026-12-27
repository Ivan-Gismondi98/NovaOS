# 0139 — Anteprime delle immagini

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0100](0100-componenti-nelle-finestre.md) e [0106](0106-rustyfiles.md)

## Contesto

RustyFiles mostrava solo l'inizio dei file di testo. Una fotografia può pesare decine di megabyte, venire da chiunque ed essere danneggiata.

## Decisione

- Si leggono i formati **JPEG** e **PNG**, riconosciuti dal contenuto e non dal nome.
- L'immagine si legge poche righe alla volta, tra un evento e l'altro, e si riduce subito a 512 pixel per lato: la finestra risponde sempre, e la memoria non dipende dalla grandezza della foto.
- Durante una copia o uno spostamento nessuna anteprima viene letta: un difetto nella lettura non può interromperli.
- I componenti hanno un nuovo elemento, `Node::image`, con una descrizione per il lettore dello schermo.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Librerie | `zune-jpeg` e `png`, già usate per sfondi e icone | Nessuna dipendenza nuova; `png` non contiene codice `unsafe`, e di `zune-jpeg` non si usano le istruzioni vettoriali |
| Limiti | 32 MiB per un file JPEG, 32.768 pixel per lato, 8 milioni di pixel per i JPEG progressivi e i PNG a passaggi | Questi ultimi vanno tenuti in memoria per intero |
| Orientamento | Quello indicato dalla fotocamera | Altrimenti molte foto scattate con il telefono sarebbero girate |
| Colori | Il profilo dell'immagine viene ignorato | Il sistema non gestisce ancora i profili |

## Alternative scartate

- **Un programma separato che legge le immagini.** È la protezione migliore, perché RustyFiles vede tutti i documenti. Richiede che un'applicazione possa avviarne un'altra senza diritti: da riconsiderare con il browser, che ne avrà bisogno.
- **Leggere l'immagine per intero.** Una foto da 12 milioni di pixel occuperebbe 36 MB e fermerebbe la finestra.
- **Anteprime nell'elenco.** Leggerebbero ogni immagine di una cartella: serve prima un posto in cui conservarle.

## Verifica

Prove di `rusty-files` su Linux, con immagini girate, progressive, a passaggi, trasparenti, troncate e alterate, e scenario `rustyfiles` in QEMU.
