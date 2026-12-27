# 0161 — Terminale per i programmi da riga di comando

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** Fase 14B della roadmap; decisioni [0067](0067-programmi-linux.md), [0071](0071-copia-dei-processi-linux.md) e [0072](0072-segnali-dei-programmi-linux.md)

## Contesto

Shell con il prompt, editor e programmi a tutto schermo non funzionavano, perché mancava un terminale. Servirà anche all'applicazione Terminale di NOVA OS.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Posizione | **Libreria nel programma che possiede la finestra** | Nessun privilegio in più: un errore danneggia solo quella finestra |
| | Nel kernel, come su Linux | Regole complesse, con dati non affidabili, nella parte più delicata |
| | Un servizio per tutti | Vedrebbe i tasti di ogni terminale, comprese le password |
| Regole | **Quelle di Linux, verificate per confronto** | I programmi esistenti ne dipendono nei dettagli |
| | Solo una parte, più semplice | Le differenze si scoprono tardi, un programma alla volta |
| Ctrl+C | **Il terminale segnala i programmi in primo piano, e chiude quelli che non lo gestiscono** | Funziona anche se il programma non risponde |
| | Un messaggio alla shell | La shell attende la fine del programma, quindi non risponde |
| Lettura | **Una richiesta al terminale, un flusso indica solo che c'è qualcosa** | Impostazioni e primo piano possono cambiare fino all'ultimo momento |
| | I tasti direttamente in un flusso | Un cambio di impostazioni non varrebbe per i tasti già inviati |

## Decisione

Come descritto in [Terminale](../compat/terminale.md).

## Conseguenze

- Chi avvia un programma in un terminale può fermarlo e fermare quelli che avvia: è ciò che si aspetta chi chiude la finestra.
- Le sequenze per colori e posizione del testo sono interpretate a parte: vedere la decisione [0163](0163-schermo-del-terminale.md).

## Verifica

Confronto con 1500 sequenze registrate su Linux e scenario `linux-terminale` in QEMU.
