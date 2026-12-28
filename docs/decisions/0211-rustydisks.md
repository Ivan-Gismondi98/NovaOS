# 0211 — RustyDisks, la finestra che ripara i dischi esterni

- **Stato:** Piano della finestra approvato; le scelte qui sotto sono state prese durante la delega della notte del 27 dicembre e restano da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0193](0193-riparazione-che-elimina.md), [0196](0196-servizio-di-riparazione.md), [0106](0106-rustyfiles.md) e [0210](0210-memoria-delle-applicazioni.md)

## Contesto

La decisione 0193 permette di eliminare una parte irrecuperabile soltanto dopo aver mostrato che cosa contiene e con una conferma ogni volta. La 0196 ha realizzato il servizio, che però non può sapere se l'utente ha davvero confermato: lo deve garantire la finestra.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove sta | Un'applicazione a sé, RustyDisks. Nome provvisorio | RustyFiles non deve poter riparare. Un controllo lungo non occupa i file |
| Come si apre | Dal menu delle applicazioni o da «Controlla un disco…» in RustyFiles | Chi trova un disco che non si legge è già in RustyFiles |
| Chi può aprirla | L'utente e RustyFiles, che può chiedere soltanto questo programma. Riceverlo non dà a RustyFiles alcun diritto | Nessun'altra applicazione può farla comparire |
| Conferma | Una perdita alla volta. «Non eliminare» è già scelto ogni volta, e «Continua» applica la scelta | Premere più volte Invio non elimina nulla. Non esiste «Elimina tutto» |
| Prima di eliminare | Se i file non sono stati copiati altrove, un avviso propone di farlo | La 0193 chiede di tentare prima il recupero |
| Perdite conservate | Restano ricordate finché non si lascia il disco, e non si ripropongono da sole | Chi ha già deciso non deve ripetere la scelta |
| Durante un lavoro | Il controllo e il recupero si possono interrompere. La correzione e l'eliminazione no | Fermarsi a metà di una scrittura lascerebbe il disco peggio di prima |
| Chiusura | Il servizio finisce ciò che sta scrivendo, poi lascia il disco. Alla fine della sessione si attende fino a un minuto | Lo stesso motivo |
| Quante | Una sola finestra | Il servizio ripara un volume alla volta |
| Rapporto | Nella cartella Documenti di chi ripara | Non può stare sul disco danneggiato |

## Alternative

- **Una scheda di RustyFiles.** Il programma che apre qualunque file avrebbe anche il canale verso la riparazione.
- **Un elenco con una casella per ogni perdita e una sola conferma.** Più rapido, ma non è «una conferma ogni volta».
- **Un pulsante «Elimina» accanto a «Conserva».** Basta un clic nel punto sbagliato. Con la scelta e poi «Continua» ne servono due.

## Conseguenze

- Con centinaia di perdite servono altrettante conferme. È una conseguenza voluta della 0193: chi non vuole deciderle copia i file altrove e prepara di nuovo il disco.
- Il gestore delle applicazioni consegna il diritto di riparare al servizio, mai alla finestra.
- Il menu delle applicazioni riconosce un'applicazione aperta da un'altra.

## Verifica

Vedi [RustyDisks](../apps/rustydisks.md#prove).
