# 0253 — Domanda, scelta e avviso sulle nuove versioni

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato il 28 dicembre 2026 il piano che la comprende: domanda al primo avvio, scelta nelle Impostazioni e avviso sulla scrivania
- **Riferimenti:** decisioni [0218](0218-pagina-aggiornamenti.md) e [0235](0235-ricerca-giornaliera.md), che completa

## Contesto

Il programma che cerca le nuove versioni esiste, ma aspetta una scelta dell'utente e nessuno gliela chiede. Quando trova qualcosa, nessuno lo dice.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando si chiede | Al primo accesso di ogni utente, se il computer sa da dove scaricare. All'ospite mai | La sua scelta finirebbe con la sessione |
| Che cosa dice la domanda | Chi si contatta, che cosa vede e che nulla si installa da solo | Il consenso vale solo se si sa a che cosa |
| Risposte | «Decidi più tardi», «Non cercare», «Cerca una volta al giorno» | Le due scelte hanno lo stesso peso. Invio, premuto per sbaglio, non decide nulla |
| Risposte immediate | Ignorate per mezzo secondo | La domanda compare da sola, magari mentre si scrive |
| «Decidi più tardi» | La domanda torna al prossimo accesso, non prima | Non deve diventare insistente |
| Avviso | Una notifica con il proprio suono, una sola volta per versione, solo a chi ha scelto la ricerca giornaliera | Ripeterla ogni giorno spingerebbe a spegnere tutto |
| Chi cerca dalle Impostazioni | Trova la versione nella pagina, senza suono né avviso nell'angolo | La sta già guardando |
| «Apri» nell'avviso | Apre la pagina Aggiornamenti | Da lì un amministratore installa |
| Nella pagina | Interruttore, «Cerca adesso», giorno dell'ultima ricerca, versione trovata con la dimensione, «Scarica e installa» | Tutto ciò che riguarda le versioni sta insieme |
| Installazione da un file | Resta, tranne mentre si scarica | Serve a chi non ha la rete |

L'ultima versione annunciata si conserva con le scelte sulle notifiche dell'utente, quindi l'avviso non si ripete dopo un riavvio.

## Alternative

- **Una pagina a tutto schermo al primo accesso.** Più evidente, ma impedirebbe di usare il computer finché non si risponde.
- **Ricerca accesa, da spegnere nelle Impostazioni.** Contatterebbe un server prima del consenso.
- **Un segno fisso nella barra.** Si può aggiungere, ma l'elenco delle notifiche già conserva l'avviso fino all'installazione.

## Conseguenze

- Oggi nessun computer mostra la domanda: manca l'indirizzo da cui scaricare. La pagina lo dice.
- La scrivania legge lo stato della ricerca ogni minuto, in un thread a parte; se non c'è un indirizzo, una volta sola.
- Chi non è amministratore riceve l'avviso, ma non può installare.
- Con «Non disturbare» l'avviso va solo nell'elenco.

## Verifica

Su Linux, prove di `rusty-settings`, `nova-desktop` e `nova-preferences`. In QEMU lo scenario `impostazioni-ricerca`: domanda, scelta, avviso, installazione dalla rete con una connessione interrotta, riavvio, conferma, e la domanda che non torna. Il server sta fuori dalla rete locale, quindi la prova riguarda anche i diritti di rete della sessione vera. **Con GitHub e su un computer fisico non è provata.**
