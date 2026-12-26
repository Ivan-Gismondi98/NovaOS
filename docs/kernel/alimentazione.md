# Spegnimento e riavvio

Quando il programma iniziale finisce, tutti gli altri programmi sono chiusi e i dischi hanno salvato i dati. Il kernel allora spegne il computer, oppure lo riavvia se il programma lo ha chiesto. Le scelte e i motivi sono nella [decisione 0083](../decisions/0083-spegnimento.md).

| Operazione | Come |
|---|---|
| Riavvio | Registro indicato dalla tabella FADT del firmware, poi quello usato da quasi tutti i PC |
| Spegnimento | Registri di controllo dell'alimentazione indicati dalla FADT, con i valori dell'oggetto `_S5_` della tabella DSDT |

`kernel/nova-acpi` legge le tabelle e `kernel/nova-hal` scrive nei registri. Se lo spegnimento non è possibile, il kernel lo scrive e si ferma: si può premere il pulsante senza perdere nulla.

## Prove

Su Linux: registri assenti, estesi o fuori dalle porte ammesse; valori mancanti, incompleti o non costanti.

In QEMU, `spegnimento`: la sessione si chiude e la macchina si spegne. Alla fine Linux controlla il filesystem.

## Limiti attuali

- Provato solo in QEMU. La DSDT contiene anche procedure che alcuni computer si aspettano prima dello spegnimento (`_PTS`): il kernel non le esegue, perché non interpreta quel linguaggio.
- `_S5_` si cerca nella sola DSDT, non nelle tabelle aggiuntive.
- I computer senza questi registri, che usano solo procedure del firmware, vanno spenti a mano.
- Mancano sospensione e pulsante di accensione.
