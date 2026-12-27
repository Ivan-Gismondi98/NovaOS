# 0153 — Archivi compressi in RustyFiles

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0106](0106-rustyfiles.md) e [0139](0139-anteprime-delle-immagini.md)

## Contesto

Molti file si ricevono e si inviano in un archivio. Un archivio può venire da chiunque, quindi va trattato come dato non fidato.

## Decisione

- RustyFiles **crea ed estrae archivi ZIP**, e ne mostra il contenuto senza estrarli.
- Valgono le regole delle copie: originali intatti, nulla viene sostituito, il risultato compare solo quando è completo, riletto e permanente. Un archivio creato viene decompresso per confronto prima di comparire.
- Il formato è letto e scritto da `src/zip.rs`. La compressione è quella di `flate2`, già usata per le immagini PNG: non entrano librerie nuove.
- Un archivio si **rifiuta intero**, senza lasciare nulla, se un nome esce dalla cartella, se contiene un collegamento, se due elementi si sovrappongono o hanno lo stesso nome, se un elemento supera la lunghezza dichiarata o ha una somma errata.

| Tema | Scelta | Motivo |
|---|---|---|
| Libreria | Codice proprio per le intestazioni | `zip`, la più usata, porta anche cifratura, numeri casuali e scritture che qui non servono; quello che serve sono circa 400 righe, provate cambiando ogni byte di un archivio |
| Formati | Solo ZIP | È quello che ogni sistema apre senza programmi aggiuntivi. TAR, 7z e RAR in seguito, se servono |
| Destinazione | La cartella mostrata. Un solo elemento tiene il proprio nome, più elementi vanno in una cartella con il nome dell'archivio | I file non si mescolano a quelli che ci sono |
| Comando | Un pulsante nei dettagli: «Comprimi», o «Estrai» se è scelto un archivio | La riga delle azioni è già piena |
| Limiti | 100.000 elementi, 64 cartelle una dentro l'altra | Bastano a un uso normale e limitano la memoria |

## Alternative scartate

- **Estrarre ciò che si può e saltare il resto.** L'utente crederebbe di avere tutto.
- **Aprire un archivio come se fosse una cartella.** Più comodo, ma ogni azione avrebbe regole diverse. Si può aggiungere in seguito.

## Verifica

Su Linux: andata e ritorno, interruzione a ogni passo, archivi creati con un altro programma, compresi undici pericolosi o errati, e ogni byte di un archivio alterato in tre modi. Gli archivi creati si aprono con `unzip` e con Python. In QEMU, scenario `rustyfiles`: una cartella diventa un archivio, che si estrae accanto; i file estratti si confrontano sul disco.
