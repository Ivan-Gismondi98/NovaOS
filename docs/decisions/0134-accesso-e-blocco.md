# 0134 — Accesso e blocco dello schermo

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere. I 10 minuti del blocco automatico sono confermati da Il Señor il 28 dicembre 2026
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0025](0025-programma-iniziale.md), [0102](0102-barra-dock-e-ripartenza.md) e [0133](0133-panoramica.md)

## Contesto

Il responsabile del progetto ha chiesto che il blocco dello schermo sia «gestito da un componente fidato, separato dalle normali applicazioni», e che nessuna finestra, notifica o contenuto della sessione sia accessibile prima dello sblocco. Deve valere anche quando un componente si interrompe.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi chiede la password | Un programma a parte, `/programmi/accesso`, avviato dal programma iniziale | Non appartiene alla sessione e non può essere sostituito da un'applicazione |
| Chi la controlla | Il servizio delle identità. La schermata riceve solo un biglietto valido una volta | Un difetto della schermata non apre lo schermo |
| Chi decide lo sblocco | Il programma iniziale, dopo aver verificato che il biglietto sia di chi ha bloccato lo schermo | La stessa regola vale dopo ogni guasto |
| Chi nasconde le finestre | Il servizio grafico, che parte bloccato e mostra soltanto la schermata di accesso | Se si interrompe, quello nuovo non mostra nulla finché non riceve l'ordine |
| Quando si blocca | Subito, con Sistema+L o dal menu dell'utente. L'avviso al programma iniziale parte dopo | Nessun istante in cui la sessione resta visibile |
| Blocco automatico | Dopo 10 minuti senza usare il computer. Ogni utente sceglie tra 1 e 30 minuti, oppure mai | Chi si allontana dimentica di bloccare. Decide il servizio grafico, che vede ogni dispositivo |
| Input | Tastiera, mouse e tocco vanno solo alla schermata. Scorciatoie e gesti del sistema non hanno effetto | Non si può agire sulle finestre senza vederle |
| Cattura e appunti | Rifiutati, anche a chi ne ha il permesso | Un'applicazione non può leggere la password né ciò che è nascosto |
| Applicazioni aperte | Continuano a lavorare | Un lavoro lungo non si perde |
| A schermo bloccato | Solo la password: né riavvio, né uscita, né altri utenti | Il lavoro aperto è di chi ha bloccato lo schermo |
| Ospite | Non può bloccare lo schermo | Non ha una password con cui sbloccarlo |
| Password errata | La stessa attesa dell'accesso, da cinque errori in poi | Una sola regola, nel servizio delle identità |

## Alternative scartate

- **Una finestra della scrivania sopra alle altre.** La scrivania può interrompersi, e in quel momento tutto tornerebbe visibile.
- **Chiudere le finestre e riaprirle.** Le applicazioni perderebbero il lavoro in corso.
- **Riavvio e spegnimento anche a schermo bloccato.** Comodi, ma chiunque potrebbe far perdere ciò che non è stato salvato. Resta il pulsante fisico.

## Conseguenze

- Una parte della memoria della sessione, al massimo 32 MiB, resta riservata alla schermata: si può sempre sbloccare.
- Chi sviluppa un'applicazione non deve fare nulla: a schermo bloccato la finestra perde il focus, come quando se ne usa un'altra.
- I segreti dell'utente restano aperti anche a schermo bloccato, perché le applicazioni continuano a lavorare.
- Se la schermata si interrompe mentre nessuno è entrato riparte tutto il sistema, come per gli altri componenti.
- Il blocco automatico non sa se si guarda un video: un'applicazione non può ancora chiedere di rinviarlo. Con la [sospensione](0286-sospensione-in-memoria.md), arrivata in seguito, lo schermo si blocca sempre.
- La schermata non elenca gli utenti: il nome va scritto. Così non si scopre chi usa il computer.
