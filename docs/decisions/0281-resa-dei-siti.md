# 0281 — Resa dei siti di oggi in NOVA Browser

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di correggere le pagine che si vedono male
- **Riferimenti:** specifica, cap. 22; decisioni [0236](0236-motore-di-nova-browser.md) e [0239](0239-memoria-e-resa-di-nova-browser.md)

## Contesto

GitHub restava vuoto, Reddit senza immagini, e su molti siti mancavano logo e icone. Confrontando le stesse pagine con Chromium si sono trovate queste cause, comuni a tutti i siti.

- Servo ha alcune funzioni complete ma **spente in partenza**. Una avvisa la pagina che un elemento è entrato nella finestra: senza, chi carica o mostra i contenuti solo allora non mostra nulla.
- Un'icona `<svg>` che dichiara il proprio spazio dei nomi, come quelle di React e di molte raccolte, veniva copiata con lo stesso attributo due volte, e la copia rifiutata.
- Un'icona presa da un'altra parte della pagina con il vecchio `xlink:href`, o senza misure proprie, restava vuota.
- Gli elenchi numerati mostravano sempre «0.», perché Servo non calcola i contatori.
- Un titolo con il testo sfumato era un riquadro colorato, e un'icona ritagliata con `mask-image` un quadrato: Servo non legge quelle proprietà.
- Un testo troppo lungo era tagliato a metà di una lettera, senza i puntini.
- Le regole con `:has()`, usate anche da applicazioni aziendali, erano ignorate insieme a tutto l'elenco in cui comparivano.
- Un'immagine SVG che dichiara solo le proporzioni si ripeteva in piccolo, invece di riempire lo spazio.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Funzioni accese | Elementi osservati, fogli di stile adottati, caratteri caricati da JavaScript, area visibile, composizione del testo, `aspect-ratio`, caratteri variabili, colore di riempimento del testo | Provate una per una: funzionano, e i siti le usano senza controllare |
| Funzioni lasciate spente | Animazioni da JavaScript, colonne, `CookieStore`, archivio IndexedDB, appunti, sfocatura dello sfondo | Nell'ordine: incompleta; senza effetto; aggira la regola dei cookie; dati che «Elimina» non toglie; la pagina non deve leggere gli appunti; troppo lenta senza scheda video |
| Icone | Correzioni in `servo-layout`, dove la decisione 0239 prepara già la copia | Valgono per tutti i siti |
| Testo sfumato | Il testo si disegna a strisce di pochi punti, ciascuna con il colore che lo sfondo ha lì | WebRender non sa ritagliare uno sfondo sulle lettere; così si vede quasi identico, senza cambiare WebRender |
| Icone ritagliate | Si disegna l'immagine della maschera, tutta del colore dello sfondo | È l'uso di quasi tutti i siti; gli altri si vedono come prima |
| Testo che non ci sta | I tre puntini sono disegnati, non presi dal carattere | Quando si disegna, i caratteri non si possono più comporre |
| Regole `:has()` | Accese, e chi le usa si ricalcola quando più in basso cambia una classe, un attributo o uno stato | Servo le ricalcolava solo aggiungendo o togliendo elementi |
| Elenchi e contatori | Un file nuovo in `servo-layout`, che visita il documento una volta quando serve un numero | Bastano le regole del CSS, senza toccare il resto |

## Conseguenze

- La differenza tra `servo-layout` originale e la nostra copia cresce. A ogni nuova versione di Servo va riveduta. Nulla è stato inviato agli autori: lo decide il responsabile del progetto.
- Ogni funzione accesa è altro codice raggiungibile da una pagina. Resta nel motore isolato, senza rete né file.
- Se una pagina aggiunge una voce in mezzo a un elenco numerato già mostrato, le voci seguenti tengono il vecchio numero finché non cambiano.

## Alternative

- **Accendere tutto ciò che Servo ha.** Una funzione incompleta è peggio di una assente: molti siti controllano se c'è, e se manca usano un'altra strada.
- **Attendere le prossime versioni di Servo.** Le correzioni servono ora; quando arriveranno, le nostre si tolgono.
