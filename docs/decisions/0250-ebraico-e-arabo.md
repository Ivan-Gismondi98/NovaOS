# 0250 — Ebraico, arabo e scrittura da destra a sinistra

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisione [0246](0246-greco-e-cirillico.md)

## Contesto

Un nome di file in ebraico o in arabo mostrava riquadri vuoti, e nessuna tastiera permetteva di scriverlo. In più i campi di testo misuravano la posizione del cursore da sinistra, che per questi alfabeti è la parte sbagliata.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Caratteri | **Noto Sans Hebrew e Noto Sans Arabic, usati solo per ciò che manca negli altri** | Stesso criterio della 0246: i testi esistenti non cambiano. Circa 160 KB per ogni programma con finestra |
| | Caratteri condivisi tra i programmi | Resta un lavoro a sé, ora più utile di prima |
| Ordine e forma delle lettere | **Quelli calcolati da `parley`**, già in uso | Segue lo standard Unicode per i testi in due direzioni e unisce le lettere arabe |
| Direzione di un campo | **La decide la prima lettera** | È la regola dello standard, e non chiede nulla all'utente |
| Dove comincia il testo | **Dal bordo destro del campo**, quando va da destra a sinistra | È dove lo cerca chi legge |
| Frecce | **Seguono ciò che si vede** | A sinistra si va avanti, come nei sistemi più diffusi |
| Backspace e Canc | **Seguono l'ordine di scrittura** | Backspace elimina l'ultima lettera scritta |
| Tastiere | **Ebraica e araba di `xkeyboard-config`** | Sono quelle stampate sui tasti |
| Tasto arabo «لا» | **Scrive due lettere** | Con il segno unico la parola non si troverebbe cercandola |
| Finestre | **Restano disposte da sinistra a destra** | Rovesciarle serve solo con una traduzione dell'interfaccia |

## Conseguenze

- Una selezione che attraversa le due direzioni può apparire in più tratti.
- `TextMeasurer` sa dove cade il cursore, quale posizione è sotto al puntatore e quali tratti sono selezionati. Senza lettere da destra a sinistra le misure sono quelle di prima.
- In un testo misto le frecce vanno avanti o indietro secondo la direzione dell'intero campo, anche dentro a una parola nell'altra.
- In RustyTerminal le parole si leggono, ma il cursore resta quello della griglia.

## Verifica

- Su Linux: frasi in ebraico, arabo e persiano con tutte le loro lettere; posizione del cursore e punti premuti; selezioni in un testo misto; lettere arabe unite; ogni tasto delle due tastiere, con e senza Maiusc.
- Scenario `scorciatoie` in QEMU: `mario` sceglie la tastiera ebraica, scrive una parola e si sposta con le frecce, poi fa lo stesso in arabo.
