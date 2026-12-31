# 0402 — Le connessioni con computer lontani crescono da sole

- **Stato:** Da rivedere: scelta di Claude durante il lavoro sulla velocità dei siti
- **Data:** 31 dicembre 2026
- **Approvata da:** In attesa
- **Riferimenti:** [protocolli di rete](../network/protocolli.md), [servizio di rete](../network/servizio-di-rete.md), [memoria facoltativa](../services/gestore-dei-servizi.md)

## Contesto

Ogni connessione TCP aveva 32 KiB per direzione. Chi invia si ferma quando li ha riempiti e attende la conferma, quindi la velocità dipende dalla distanza. Con un server a 100 millisecondi, nella rete simulata, 5 milioni di byte richiedevano 16 secondi, cioè circa 2,5 Mbit/s con qualsiasi linea. Su un server vicino il limite non si nota.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Partire da 32 KiB e raddoppiare quando in un viaggio passa più di un terzo della capienza** | La memoria va solo a chi la usa. Il metodo è quello dei sistemi più diffusi |
| 1 MiB per tutte le connessioni | Con 128 connessioni servirebbero 256 MB |
| Una capienza fissa un po' più grande | Costa a tutte, e resta lenta con i server lontani |

## Decisione

- Una connessione cresce fino a 1 MiB per direzione. Bastano per circa 80 Mbit/s con un server a 100 millisecondi.
- Tutte insieme possono occupare 8 MB in più. Finito il posto restano come sono, e nessuna si ferma.
- Gli 8 MB sono memoria facoltativa del servizio di rete. Se il sistema non può darla, le connessioni restano a 32 KiB come prima.
- La capienza non diminuisce: la memoria torna libera quando la connessione si chiude.
- All'inizio l'invio accelera in base ai byte confermati, come nella RFC 3465.

## Conseguenze

- `smoltcp` riceve la modifica [`smoltcp-0010`](../../third_party/README.md).
- Tra il servizio e il programma restano 32 KiB per direzione. Sono sullo stesso computer e si svuotano in fretta, quindi non dipendono dalla distanza.
- Un server può far crescere la propria connessione inviando molti dati, ma non oltre i limiti detti.
- Non è il Network Performance Engine della REV19: non divide la linea tra le applicazioni e non dà precedenze. Quelle scelte restano aperte.

## Verifica

Con le prove di `network/nova-net-stack`, su una rete simulata con un ritardo di 50 millisecondi per direzione:

- 5 milioni di byte in 1,5 secondi, e in 15,9 senza la memoria in più;
- dati uguali anche perdendo pacchetti mentre la connessione cresce.

La linea simulata non ha un limite di velocità: il tempo misura solo le attese dovute alla distanza. Con siti veri non è ancora provato.
