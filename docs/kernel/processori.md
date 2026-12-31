# Processori

Il kernel usa tutti i processori elencati dal firmware, fino a 64. Le scelte e i motivi sono nella [decisione 0007](../decisions/0007-piu-processori.md).

## Avvio

1. Il primo processore prepara memoria, interrupt e timer.
2. Per ogni altro crea uno stack con pagina di protezione, i segmenti e gli stack per gli errori gravi.
3. Copia il codice di avvio in una pagina sotto il primo MiB e invia i messaggi previsti dai produttori.
4. Il nuovo processore passa da 16 a 64 bit con le stesse tabelle di pagina e le stesse protezioni, poi si dichiara attivo.
5. Finiti gli avvii, la pagina torna non mappata.

Un processore che non risponde entro mezzo secondo viene segnalato e ignorato. Se parte in ritardo, si ferma da solo.

## Topologia

Ogni processore, quando si attiva, legge la propria posizione. Le scelte e i motivi sono nella [decisione 0180](../decisions/0180-topologia-dei-processori.md).

| Informazione | Fonte |
|---|---|
| Core, che due processori possono dividersi | Istruzione CPUID |
| Gruppo con la stessa cache più grande | CPUID |
| Core veloce o efficiente | CPUID, sui processori Intel e AMD che ne hanno di tipi diversi |
| Nodo, cioè gruppo di processori con la propria memoria | Tabella SRAT del firmware |

Quando più processori sono liberi, un thread va nell'ordine:

1. dove il core non lavora già per un altro thread;
2. sul tipo di core adatto: veloce per le classi Critical, Realtime e Interactive, efficiente per Background e Idle;
3. sull'ultimo processore che ha usato, poi sullo stesso nodo, poi sulla stessa cache.

Se si libera un posto migliore per i primi due criteri, il thread ci passa alla fine del turno. Un processore libero non resta mai fermo quando un thread può usarlo.

Anche la memoria segue il nodo: le pagine nuove si prendono vicino al processore che le chiede, e dagli altri nodi solo quando mancano. Vedere [Memoria del kernel](memoria.md#memoria-vicina).

I dati letti possono essere sbagliati, soprattutto in una macchina virtuale: guidano solo la scelta del processore e delle pagine, mai la sicurezza.

## Messaggi tra processori

| Messaggio | Effetto |
|---|---|
| Scarta le traduzioni | Chi lo riceve dimentica gli indirizzi memorizzati e conferma |
| Risveglio | Il processore controlla se un thread pronto deve prendere il posto di quello attuale |
| Arresto | Dopo un panic ferma gli altri, anche con gli interrupt disabilitati |

## Regole

- `nova_hal::Lock` protegge i dati condivisi. Mentre attende, risponde alle richieste degli altri processori.
- Fuori da `Lock` non si attende un altro processore con gli interrupt disabilitati.
- Una pagina torna all'allocatore solo dopo che tutti hanno scartato le traduzioni. Chi attende le risposte senza tenere un blocco continua a ricevere gli interrupt.
- I messaggi sulla seriale non si mescolano; un panic scrive senza attendere gli altri.

## Prove

`processori` fa lavorare insieme quattro processori su heap, pagine e un contatore condiviso. `liberata-altro` verifica che un processore non raggiunga più una pagina liberata da un altro.

Le prove sono state controllate alterando il codice: senza la richiesta di scartare le traduzioni la pagina resta leggibile; senza le risposte durante l'attesa i processori si bloccano; un processore inesistente viene segnalato e gli altri partono.

`topologia` avvia due CPU con due core da due processori ciascuna: quattro thread devono avere un core a testa. Senza il primo criterio non succede mai. Ogni processore chiede poi 256 pagine, che devono trovarsi tutte nel proprio nodo.

## Limiti attuali

- Il primo processore gestisce tutte le scadenze.
- Un thread che cambia nodo lascia la propria memoria dove si trova.
- La scelta tra core veloci ed efficienti è provata solo con risposte simulate: QEMU non ne ha di tipi diversi.
- Provato solo in QEMU con emulazione software.
