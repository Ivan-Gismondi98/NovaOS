# Claude Code

[Claude Code](https://code.claude.com/docs) è il programma di Anthropic che scrive e corregge codice dal terminale. In NOVA OS si usa la versione ufficiale per Linux, senza modifiche. Non fa parte del sistema. I motivi delle scelte sono nella [decisione 0314](../decisions/0314-claude-code-nel-terminale.md).

![Claude Code in RustyTerminal: il messaggio «ciao» e la risposta che chiede di accedere](../design/prototipo/nova-os-claude-code.jpg)

*Schermata reale in QEMU, senza un account.*

## Stato

| Prova | In QEMU |
|---|---|
| Si apre in RustyTerminal, con colori e simboli | Riesce |
| Domanda sulla cartella, schermata principale, testo scritto | Riesce |
| `claude --version`, `--help` | Riesce, in circa 25 secondi con il processore simulato |
| Accesso con un account, risposte, modifica di un file | Da provare su un computer vero |

## Preparare il pacchetto

```text
cargo nova claude-code
cargo nova run --scenario claude-code
```

Il primo comando scarica la versione 2.1.358 dall'archivio npm di Anthropic, ne controlla l'impronta e crea `target/nova/claude-code/claude-code.nova`, circa 380 MB. Va eseguito su Ubuntu, perché aggiunge `bash`, `git` e gli altri comandi con cui Claude Code lavora.

Il programma ha una licenza di Anthropic, con [queste condizioni](https://code.claude.com/docs/en/legal-and-compliance): il pacchetto è per il proprio computer e non va pubblicato. È firmato con la chiave di prova.

## Uso

- In NOVA OS aperto con `cargo nova desktop` si installa da [RustyStore](rustystore.md#applicazioni-preparate-su-questo-computer), se il pacchetto è pronto.
- Si apre dalle Applicazioni, oppure dalla [shell](shell.md#applicazioni) scrivendo `claude-code`.
- Per l'accesso si scrive `/login`. Il link si seleziona e si copia con il tasto destro, si apre nel browser di Windows, che ha [appunti in comune](../development/build-e-test.md#copiare-e-incollare-con-windows) con NOVA OS, e il codice si incolla allo stesso modo. Il sito di Anthropic non riconosce ancora NOVA Browser.
- Chiede tre permessi: rete, lettura dei documenti e loro modifica. Senza la rete non risponde.
- Parte nel suo modo automatico: decide da sé quali operazioni sono sicure. Maiusc+Tab passa a quello che chiede conferma.
- Lavora nella cartella Documenti. Non vede altri file, a parte i propri.
- Ciò che scrivi e i file che legge per rispondere arrivano ad Anthropic.

## Limiti attuali

- Usa fino a 2 GB di memoria e si avvia lentamente, perché NOVA OS copia in memoria il programma intero.
- `claude doctor` segnala che la ricerca interna non funziona. Lo stesso comando, avviato a mano, riesce: la causa probabile è il tempo massimo, che con il processore simulato non basta.
- Non si aggiorna da solo: serve un nuovo pacchetto.
- Non si accorge dei file cambiati da altri programmi mentre è aperto.
- I comandi sono quelli contenuti nel pacchetto. Compilatori e altri strumenti non ci sono.
