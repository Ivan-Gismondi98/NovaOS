# RustyTerminal

La finestra dei programmi che si usano da riga di comando. Le scelte e i motivi sono nella [decisione 0159](../decisions/0159-rustyterminal.md); le regole del terminale sono in [Terminale](../compat/terminale.md).

![RustyTerminal in NOVA OS: bash di Ubuntu con testo colorato e una cornice in NOVA Pure, e un programma finito con un errore in NOVA Deep Blue](../design/prototipo/nova-os-terminale.jpg)

*Schermate reali in QEMU, affiancate.*

## Come si apre

- **RustyTerminal**, tra le applicazioni, apre la [shell di NOVA OS](shell.md).
- Le applicazioni per Linux che lo richiedono si avviano dal dock o dal launcher come le altre. Il manifesto contiene:

```text
ambiente = linux
terminale = sì
```

Se serve più memoria la si dichiara, per esempio con `memoria = 512`: sono i MiB per il programma e per quelli che avvia, e la finestra ha i propri. Senza, sono 128. RustyStore e le Impostazioni mostrano la quantità, e se non è libera l'applicazione non si apre. La rete c'è solo se il manifesto la chiede e l'utente la concede.

Un programma installato così si apre anche dalla [shell](shell.md#applicazioni), scrivendone il nome. Ha una finestra sua, con le sue cartelle: la shell e i suoi comandi non vedono i file del pacchetto.

Senza `ambiente = linux`, `terminale = sì` vale solo per la shell del sistema: un'applicazione installata non si avvia.

## Uso

| Azione | Come |
|---|---|
| Copiare | Selezionare con il puntatore, anche partendo dal margine, poi Ctrl+C oppure Ctrl+Maiusc+C |
| Incollare | Ctrl+V, Ctrl+Maiusc+V oppure Maiusc+Ins |
| Copiare e incollare con il puntatore | Tasto destro: copia ciò che è selezionato, altrimenti incolla |
| Selezionare una parola o una riga | Due o tre clic |
| Selezionare in un programma che usa il puntatore | Tenere premuto Maiusc |
| Rivedere ciò che è uscito dallo schermo | Rotella, dito, Maiusc+Pag su e Pag giù, Maiusc+Inizio e Fine |
| Interrompere un programma | Ctrl+C, senza nulla di selezionato |

- Si conservano 5000 righe.
- Una riga andata a capo per mancanza di spazio si copia intera.
- Se si incollano più righe in un programma che le eseguirebbe subito, prima compare una domanda che le mostra.
- Se si chiude la finestra mentre la shell esegue qualcosa, compare una domanda. Poi ogni programma ha un secondo per finire.
- Quando il programma finisce la finestra si chiude. Dopo un errore resta aperta, con il codice.
- Il testo segue la dimensione scelta nelle Impostazioni.

## Permessi

RustyTerminal parte con le cartelle e i permessi dell'applicazione che mostra, e nient'altro. Il programma non riceve lo schermo, non può leggere gli appunti e non conosce il titolo della finestra. Il titolo che sceglie compare dopo il nome dell'applicazione.

## Prove

- **Su Linux:** tasti, dimensione, selezione nelle due direzioni, testo su più righe, cronologia che resta ferma mentre arriva altro testo, programmi che usano il puntatore, chiusura, titolo.
- **In QEMU, scenario `terminale`:** due utenti usano `bash` di Ubuntu, uno con mouse e tastiera e uno con il tocco.
- **In QEMU, scenario `terminale-strumenti`:** `git` e Python di Ubuntu in un'applicazione che dichiara 512 MiB. Python ne scrive 300, git salva una nota. La rete funziona per chi la concede, ed è negata a chi rifiuta.
- **In QEMU, scenario `claude-code`:** il programma ufficiale [Claude Code](claude-code.md), con i suoi colori e i suoi simboli.
- **In QEMU, scenario `appunti-condivisi`:** testo copiato e incollato tra il terminale e il [computer che ospita NOVA OS](../development/build-e-test.md#copiare-e-incollare-con-windows).
- **In QEMU, scenario `shell-dal-vivo`:** la [shell di NOVA OS](shell.md#prove).

## Limiti attuali

- Manca il corsivo: compare come testo normale.
- Le parole ebraiche e arabe si leggono, ma il cursore non segue la loro direzione.
- I testi cinesi, giapponesi e coreani si leggono, su due colonne per lettera, dopo aver installato i [loro caratteri](pacchetti.md#caratteri). Senza, restano vuoti, come alcune figure.
- I programmi che usano il puntatore ricevono solo il pulsante sinistro e la rotella: il destro serve per copiare e incollare.
- Il segnale acustico non ha effetto.
- Allargando la finestra le righe già andate a capo non si ricompongono.
- Lo schermo tattile vero non è stato provato.
