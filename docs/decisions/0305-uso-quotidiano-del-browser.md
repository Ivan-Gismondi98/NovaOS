# 0305 — Ingrandire le pagine, nome del sito sempre visibile e server che cambiano connessione

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di colmare le lacune del browser
- **Riferimenti:** specifica, cap. 22; decisioni [0300](0300-schede-e-impostazioni-del-browser.md) e [0302](0302-connessioni-dei-siti.md)

## Contesto

La terza prova con siti veri ha mostrato due difetti. ANSA perdeva ancora alcune foto, ogni volta diverse. Con un indirizzo lungo, la barra mostrava la fine e nascondeva il nome del sito. Mancava poi un modo per ingrandire una pagina.

Le foto si perdevano per due motivi, riprodotti con un server che invita a cambiare connessione ogni 30 richieste. Una richiesta poteva incontrare più server in chiusura di seguito, e dopo tre tentativi si arrendeva. Le connessioni chieste e non più utili si aprivano lo stesso, una dopo l'altra: 221 per 120 immagini.

Nelle prove in QEMU una domanda è comparsa mentre si scriveva un indirizzo, e Invio ha accettato un file.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Ingrandimento | Dal 50% al 300%, per la scheda, con Ctrl e +, −, 0. Il valore compare nella barra e lì si annulla | Sono i tasti degli altri browser |
| Ingrandimento di tutte le pagine | Nelle impostazioni, e si conserva | Chi vede poco non deve ripeterlo ogni volta |
| Ricordare l'ingrandimento di ogni sito | No | Nel file delle scelte resterebbe l'elenco dei siti visitati |
| Domanda che compare mentre si scrive | Il primo pulsante scelto è quello che rifiuta | Invio, già in arrivo, accettava un file o un permesso |
| Indirizzo lungo | Si vede l'inizio | Il nome del sito dice a chi si sta scrivendo |
| Il server dice di mandare la richiesta altrove, o non l'ha accettata | Si ripete, fino a 40 volte in tutto | Lo dice il server: non l'ha elaborata |
| Richiesta forse arrivata, senza risposta | Resta il limite di due ripetizioni | Vedere la decisione 0302 |
| Connessione chiesta prima che se ne aprisse un'altra che basta | Dopo 200 millisecondi si rinuncia, e il motore usa l'altra | Non si apre ciò che non serve |
| Connessione interrotta | Prima si consegna ciò che era già arrivato | Un server può rispondere a tutto e chiudere mentre gli si scrive |

## Conseguenze

Con lo stesso server di prova arrivano tutte le 120 immagini, con 5 connessioni.

## Limiti

- Un'immagine interrotta a metà resta incompleta, come negli altri browser.
- Il server di prova è un programma esterno, usato solo durante lo sviluppo: nessuna prova automatica ripete il caso. Le regole delle connessioni e della barra hanno prove proprie.
- Ctrl e la rotellina non ingrandiscono: i componenti della finestra non dicono ancora quali tasti sono premuti mentre si scorre.
- Il nome di un sito più lungo della barra si vede solo in parte.
