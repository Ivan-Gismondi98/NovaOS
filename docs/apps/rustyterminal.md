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

Senza `ambiente = linux`, `terminale = sì` vale solo per la shell del sistema: un'applicazione installata non si avvia.

## Uso

| Azione | Come |
|---|---|
| Copiare | Selezionare con il puntatore, poi Ctrl+Maiusc+C |
| Incollare | Ctrl+Maiusc+V, oppure Maiusc+Ins |
| Selezionare una parola o una riga | Due o tre clic |
| Selezionare in un programma che usa il puntatore | Tenere premuto Maiusc |
| Rivedere ciò che è uscito dallo schermo | Rotella, dito, Maiusc+Pag su e Pag giù, Maiusc+Inizio e Fine |
| Interrompere un programma | Ctrl+C |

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
- **In QEMU, scenario `shell-dal-vivo`:** la [shell di NOVA OS](shell.md#prove).

## Limiti attuali

- Manca il corsivo: compare come testo normale.
- Le parole ebraiche e arabe si leggono, ma il cursore non segue la loro direzione.
- I caratteri che il font non ha, come quelli cinesi o alcune figure, restano vuoti.
- Il puntatore dei programmi riceve solo il pulsante sinistro e la rotella.
- Il segnale acustico non ha effetto.
- Allargando la finestra le righe già andate a capo non si ricompongono.
- Lo schermo tattile vero non è stato provato.
