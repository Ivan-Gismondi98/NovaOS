# 0327 — Codice in comune tra i processi di un programma Linux

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha approvato la tappa, per VSCodium; le scelte tecniche sono dell'autore
- **Riferimenti:** decisioni [0067](0067-programmi-linux.md) e [0323](0323-programmi-che-collaborano.md)

## Contesto

VSCodium usa Chromium, che avvia almeno sei processi dallo stesso file, lungo oltre 200 MB. Finora ogni processo ne leggeva una copia propria: finivano la memoria prima di mostrare la finestra. Lo stesso valeva, in piccolo, per ogni programma Linux che ne avvia altri.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Contenuto definitivo | La chiamata `SealPages` rende definitive le [pagine da condividere](../kernel/memoria-condivisa.md#pagine-da-condividere) | Da allora nessuno può più ottenerne la scrittura, nemmeno chi le ha create |
| Quando si può | Solo se nessun processo ha tra i propri indirizzi una parte che potrebbe modificare | Togliere il permesso di scrittura non basta: potrebbe tornare |
| Esecuzione | Permessa solo per le pagine definitive | Resta la regola di NOVA OS: ciò che si esegue non si può modificare, da nessun processo |
| Chi la usa | Il traduttore Linux, per i file di almeno 1 MiB nelle cartelle in sola lettura: programma, librerie, dati | Sono i file del pacchetto, che il programma non può cambiare |
| Chi la riceve | I processi avviati dopo, insieme ai file aperti | Nessun registro in comune, e nessuna applicazione vede il codice di un'altra |
| Chi vuole scriverci | Riceve una copia della sola parte che modifica | È ciò che fa Linux con `MAP_PRIVATE` |

Le pagine contano una volta sola, a chi ha letto il file per primo.

## Alternative

- **Concedere più memoria.** Sei copie dello stesso codice restano uno spreco, e su un computer con poca memoria il programma non partirebbe.
- **Leggere le pagine dal disco al primo uso.** È il passo successivo: farebbe partire prima i programmi grandi. Richiede che il kernel chieda pagine a un servizio, quindi una decisione a parte. Si aggiungerebbe a questa.
- **Riconoscere le pagine uguali.** Il kernel dovrebbe confrontarle di continuo, e i tempi rivelerebbero a un programma il contenuto di un altro.

## Limiti

- Una libreria caricata da due processi, ma da nessuno dei loro antenati, resta in due copie.
- Il primo processo legge ancora ogni file per intero.

## Verifica

`check_sealed` in `userland/nova-test-program/src/placed.rs` controlla le regole del kernel. `check_fixed` in `compat/nova-linux-test/src/shared.rs` riesce su Linux e in NOVA OS, con lo scenario `linux`.
