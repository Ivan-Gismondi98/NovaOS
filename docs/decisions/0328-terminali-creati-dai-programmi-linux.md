# 0328 — Terminali creati dai programmi Linux

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha approvato il terminale interno di VSCodium; le scelte tecniche sono dell'autore
- **Riferimenti:** decisioni [0067](0067-programmi-linux.md) e [0323](0323-programmi-che-collaborano.md), [terminale](../compat/terminale.md)

## Contesto

Un editor mostra una shell in una propria parte della finestra. Su Linux crea un terminale con `/dev/ptmx`, avvia la shell da un lato e dall'altro legge ciò che scrive. In NOVA OS un programma poteva solo usare il terminale ricevuto da RustyTerminal, non crearne uno.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi segue le regole del terminale | Un processo a parte per ogni terminale, con le stesse regole di RustyTerminal | Deve rispondere alla shell anche mentre l'editor è occupato |
| Tra l'editor e il terminale | Due flussi, tasti e uscita, e il canale che usa ogni altro programma | Nessun protocollo nuovo |
| Chi vi entra | Il processo che l'editor crea copiando se stesso, quando chiede il terminale per sé | È ciò che fanno `forkpty` e le librerie che lo sostituiscono |
| Numero del processo | Dentro il terminale quello del primo programma, per l'editor un altro | Gruppi e segnali del terminale restano come in RustyTerminal |
| Chi può aprirlo | Solo chi lo ha creato e i processi che avvia | Un'applicazione non raggiunge i terminali di un'altra |
| Fine | Il terminale si chiude con la shell. Se si chiude l'editor, i programmi ne sono avvisati | Come su Linux |

## Alternative

- **Seguire il terminale dentro l'editor.** Le richieste della shell attenderebbero che l'editor faccia una chiamata.
- **Aprire RustyTerminal accanto all'editor.** Funziona già, ma l'editor non saprebbe che cosa accade: niente errori riconosciuti, né comandi avviati dai suoi menu.

## Limiti

- L'editor non vede quale programma è in esecuzione nel terminale: mostra sempre il nome della shell.
- Un terminale regge circa 45 programmi insieme.

## Verifica

`compat/nova-linux-test/src/console.rs` riesce su Linux e in NOVA OS, con lo scenario `linux`: dimensione, tasti corretti, Ctrl+C, due terminali insieme, chiusura dai due lati.
