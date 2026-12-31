# Archivi e aggiornamenti

Un archivio è una cartella di [pacchetti](pacchetti.md) con un indice firmato, pubblicata da un server HTTP o HTTPS. Le scelte e i motivi sono nella decisione [0064](../decisions/0064-archivi-di-pacchetti.md).

| Parte | Compito |
|---|---|
| `applications/nova-repository` | Formato dell'indice, dipendenze e aggiornamenti |
| `applications/nova-repository-client` | Scaricamento, e installazione tramite il servizio `pacchetti` |
| `cargo nova repository` | Creazione dell'indice |
| [RustyStore](rustystore.md) | Programma per l'utente, che conserva indirizzo, chiave e ultimo numero di ogni archivio |

## Creare un archivio

```sh
cargo nova key ~/chiavi/archivio
cargo nova repository archivio --key ~/chiavi/archivio --name "Il mio archivio" --days 30
```

Il comando legge i file `.nova` della cartella, sceglie la versione più recente di ogni applicazione per ogni [processore](pacchetti.md#manifesto) e scrive `indice.nova`. Va ripetuto quando i pacchetti cambiano e prima della scadenza. I nomi dei file possono contenere solo lettere non accentate, cifre, `-`, `.` e `_`.

## Uso

1. Si scarica l'indice, che deve avere la firma dell'archivio, non essere scaduto e non precedere l'ultimo visto. Contiene i manifesti: per scegliere non serve altro. Ciò che è per un altro processore si scarta subito.
2. `Index::plan` elenca che cosa installare, prima ciò che serve alle altre applicazioni. `Index::updates` elenca le nuove versioni di quelle installate, solo se firmate dalla stessa chiave o da una che quella ha [autorizzato](pacchetti.md#cambiare-chiave).
3. L'utente accetta gli editori e un amministratore [autorizza](pacchetti.md#installazione).
4. Ogni pacchetto passa dalla rete al servizio `pacchetti` senza un file intermedio. Manifesto, chiave e lunghezza devono essere quelli dell'indice, poi il servizio ripete i propri controlli.

Il programma che scarica non può modificare le applicazioni: al massimo propone un pacchetto errato, che il servizio rifiuta.

## Come si scarica

Valgono le stesse regole per i pacchetti e per le [versioni del sistema](../boot/versioni-del-sistema.md#ricerca-e-scaricamento).

- **Altri indirizzi.** Il server può indicare che un file è altrove, al massimo cinque volte. Si accetta solo da un indirizzo `https` a un altro `https`: così chi osserva la rete non può mandare NOVA OS su un altro server.
- **Interruzioni.** Un file di almeno 1 MiB riprende da dove era arrivato, se il server lo permette. Ogni volta si riparte dall'indirizzo iniziale, perché quello indicato può scadere. Impronte e firma si controllano comunque sul risultato.

## Formato dell'indice

| Byte | Contenuto |
|---|---|
| 8 | `NOVAIDX` e versione del formato, 1 |
| 64 | Firma Ed25519 di tutto il resto, preceduto dai primi 8 byte |
| 8 + 8 | Numero, che cresce a ogni modifica, e scadenza in secondi dal 1970 |
| 1 | Lunghezza del nome dell'archivio, poi il nome |
| | Per ogni applicazione: chiave, lunghezza del pacchetto (8), lunghezza del percorso (2) e del manifesto (4), percorso, manifesto |

Al massimo 2 MiB, in ordine di identificativo e di processore.

## Prove

Su Linux: ogni bit alterato e ogni interruzione dell'indice vengono rifiutati, così come indici vecchi o scaduti, pacchetti diversi da quelli elencati, risposte HTTP ambigue e dipendenze circolari o mancanti.

In QEMU, scenario `archivio`: da un server di prova arrivano un'applicazione con ciò che le serve e l'aggiornamento di una già installata. Vengono rifiutati una chiave diversa e un pacchetto al posto di un altro. Alla fine Linux controlla il disco. `arm64-archivio` è la stessa prova su ARM64.

## Limiti attuali

- Con un indirizzo `http` la connessione **non è cifrata**: chi la osserva può vedere che cosa si scarica, ma non cambiarlo.
- Con `https` il server deve usare TLS 1.3. Un certificato [revocato](../network/connessioni-cifrate.md#certificati-revocati) si rifiuta, se arriva l'elenco di chi lo garantiva. Altrimenti resta la firma dell'archivio.
- Uno scaricamento cifrato riuscito è provato su Linux. In QEMU è provato il rifiuto di un certificato sconosciuto e di uno revocato, nello scenario `permessi`.
- Si installa solo la versione più recente, e uno scaricamento interrotto ricomincia da capo.
- La scadenza dipende dall'orologio del computer.
- Le risposte HTTP a pezzi non sono previste.
