# Processori

Il kernel usa tutti i processori elencati dal firmware, fino a 64. Le scelte e i motivi sono nella [decisione 0007](../decisions/0007-piu-processori.md).

## Avvio

1. Il primo processore prepara memoria, interrupt e timer.
2. Per ogni altro crea uno stack con pagina di protezione, i segmenti e gli stack per gli errori gravi.
3. Copia il codice di avvio in una pagina sotto il primo MiB e invia i messaggi previsti dai produttori.
4. Il nuovo processore passa da 16 a 64 bit con le stesse tabelle di pagina e le stesse protezioni, poi si dichiara attivo.
5. Finiti gli avvii, la pagina torna non mappata.

Un processore che non risponde entro mezzo secondo viene segnalato e ignorato. Se parte in ritardo, si ferma da solo.

## Messaggi tra processori

| Messaggio | Effetto |
|---|---|
| Scarta le traduzioni | Chi lo riceve dimentica gli indirizzi memorizzati e conferma |
| Risveglio | Un processore in attesa controlla se ha un lavoro |
| Arresto | Dopo un panic ferma gli altri, anche con gli interrupt disabilitati |

## Regole

- `nova_hal::Lock` protegge i dati condivisi. Mentre attende, risponde alle richieste degli altri processori.
- Fuori da `Lock` non si attende un altro processore con gli interrupt disabilitati.
- Una pagina torna all'allocatore solo dopo che tutti hanno scartato le traduzioni.
- I messaggi sulla seriale non si mescolano; un panic scrive senza attendere gli altri.

## Prove

`processori` fa lavorare insieme quattro processori su heap, pagine e un contatore condiviso. `liberata-altro` verifica che un processore non raggiunga più una pagina liberata da un altro.

Le prove sono state controllate alterando il codice: senza la richiesta di scartare le traduzioni la pagina resta leggibile; senza le risposte durante l'attesa i processori si bloccano; un processore inesistente viene segnalato e gli altri partono.

## Limiti attuali

- Il primo processore gestisce timer e lavori rinviati; gli altri eseguono un lavoro alla volta, finché non ci sarà lo scheduler.
- Nessuna informazione su topologia, NUMA o core di tipo diverso.
- Provato solo in QEMU con emulazione software.
