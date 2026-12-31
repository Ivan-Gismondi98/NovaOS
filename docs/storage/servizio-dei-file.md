# Servizio dei file

Un programma isolato, `nova-storage`, usa il disco per conto degli altri. I programmi non vedono mai il disco: ricevono un canale che dà accesso a **una cartella**, con diritti precisi. Il servizio stesso raggiunge soltanto la propria [partizione](../drivers/dischi.md#parti-di-un-disco). Le scelte e i motivi sono nella [decisione 0019](../decisions/0019-servizio-dei-file.md).

```text
programma ── canale con una cartella ── nova-storage ── canale della partizione ── driver ── disco
```

| Parte | Compito |
|---|---|
| `storage/nova-file-protocol` | Richieste e risposte |
| `storage/nova-file-server` | Diritti, percorsi e file aperti; si prova su Linux |
| `storage/nova-partition` | Tabelle delle partizioni GPT e, per i dischi esterni, MBR |
| `storage/nova-storage` | Il programma: canali, memoria condivisa, partizione |

## Permessi

- **Il canale è il permesso.** Non esistono percorsi validi per tutto il sistema né utenti privilegiati: senza canale non si raggiunge nulla.
- **I diritti sono lettura e scrittura**, separati. La lettura riguarda file ed elenchi; la scrittura anche creazione, eliminazione e spostamento.
- **I percorsi partono dalla cartella del canale** e non ne escono: `..`, `.` e la barra iniziale non sono validi, i collegamenti simbolici non vengono seguiti.
- **Chi ha una cartella può concederne una interna**, con diritti uguali o minori, mai maggiori.

## Uso

Un programma collega una memoria condivisa, apre un file e ne scambia i dati con quella memoria. Le letture più corte del richiesto indicano la fine del file.

Il contenuto diventa permanente con `Sync`, oppure da solo: dopo un secondo senza richieste, o al più tardi cinque secondi dopo la prima modifica.

Due programmi che modificano lo stesso file si coordinano bloccandone una parte o tutto. È un avviso tra loro: letture e scritture non lo controllano. Chiusura del file e fine del programma lo tolgono sempre. I motivi sono nella decisione [0233](../decisions/0233-blocchi-sui-file.md).

Un file eliminato resta utilizzabile per chi lo ha già aperto e libera lo spazio alla chiusura.

## Limiti per programma

| Risorsa | Limite |
|---|---|
| File aperti per canale | 1024, quanti ne può avere un programma per Linux |
| File aperti da tutti insieme | 8192. Chi ne ha meno di 64 può aprirne comunque |
| Canali serviti insieme | 500 |
| Blocchi per canale | 128 |
| Percorso | 960 byte |
| Memoria condivisa | Una per canale, fino a 4 MiB |
| Memoria del servizio | 16 MB per ogni volume, programma compreso |

## Ordine e letture ripetute

- Il servizio risponde a chi ha una richiesta pronta, una per volta, e chi è appena stato servito passa in fondo. I canali fermi non costano quasi nulla.
- Ricorda fino a 4 MiB di ciò che ha letto di recente. Le scritture arrivano subito al disco, quindi uno spegnimento improvviso non fa perdere di più.
- Un salvataggio rende permanente ciò che hanno scritto tutti. Se nel frattempo non è cambiato nulla, il successivo non arriva al disco.

I motivi e le misure sono nella decisione [0364](../decisions/0364-servizio-dei-file-piu-pronto.md).

## Errori

- Una richiesta errata riceve un rifiuto; un protocollo diverso chiude solo quel canale.
- Chi non legge le risposte perde il canale, senza rallentare gli altri.
- Dopo un errore del disco durante una modifica **il servizio termina**. Un nuovo avvio riparte dall'ultimo stato coerente: riavviarlo spetta a chi lo ha avviato, di norma il [gestore dei volumi](volumi.md).

### Se il servizio si interrompe

Il gestore dei volumi lo riavvia, e le applicazioni ritrovano i file aperti senza accorgersene, salvo per due casi:

- la richiesta che era in corso riceve un errore;
- se c'erano modifiche non ancora permanenti, i file aperti in scrittura danno un errore finché non si chiudono e si riaprono. Così un'applicazione che stava salvando lo sa, e può ripetere.

Le modifiche recenti non ancora permanenti si perdono, come dopo uno spegnimento improvviso. Non vale per i dischi esterni, né se è il kernel a fermare il servizio, né per chi ha più di 64 file aperti sullo stesso volume. I motivi sono nella decisione [0332](../decisions/0332-file-che-sopravvivono-al-servizio.md).

Il 29 dicembre 2026 un utente vero aveva perso l'accesso ai file aperti: per eliminarne uno grande la libreria ne elencava in memoria ogni blocco, e lo spazio finiva. Anche quella causa è corretta: vedere [`rsext4-0008`](../../third_party/README.md).

Il 30 dicembre 2026 lo spazio è finito di nuovo, dopo l'installazione di un'applicazione con quasi 4000 file: da quel momento non se ne poteva installare un'altra. In memoria restava una copia di ogni parte della struttura del disco modificata, circa 2 MB ogni 4000 file, e non si liberava mai: le installazioni si sommavano. Ora il servizio salva appena ne attendono più di 64, e la libreria ne conserva al massimo 256 dopo il salvataggio ([`rsext4-0009`](../../third_party/README.md)). Dopo otto installazioni da 4000 file la memoria in più era 15,7 MB, oltre il limite; ora resta tra 1,2 e 1,3 MB.

Su un computer veloce bastava anche una sola installazione: migliaia di file arrivano prima del salvataggio successivo, e tutte le modifiche attendevano insieme. Con 8000 file servivano 8 MB, ora 1,9.

### Dischi grandi

La memoria per aprire un disco dipende dalla lunghezza del suo registro delle modifiche, che Linux crea fino a 1 GiB. Fino al 30 dicembre 2026 un disco ext4 da 128 GiB o più, preparato da Linux, fermava il servizio: servivano oltre 14 MB. Ora per 1 TiB ne bastano 4,5, o 6,6 dopo un'interruzione ([`rsext4-0011`](../../third_party/README.md)). I dischi preparati da NOVA OS hanno un registro più corto e non avevano il problema.

## Prove

Su Linux: regole del servizio su un vero filesystem ext4, protocollo e tabelle delle partizioni, confrontate con quelle di `sfdisk`.

Sempre su Linux, la prova `installation` di `storage/nova-filesystem` misura la memoria usata mentre si installano applicazioni con migliaia di file su un disco da 9 GiB, che poi controlla con gli strumenti di Linux. Misura anche quella per aprire un disco da 1 TiB. In QEMU, lo scenario `copie` usa un disco USB da 140 GiB.

In QEMU, scenario `file`: un disco con due partizioni, creato dagli strumenti di Linux.

- File scritti da Linux e letti da NOVA, e viceversa.
- Percorsi che tentano di uscire dalla cartella, diritti insufficienti, richieste casuali, troppi client.
- Servizio fermato all'improvviso e disco che scompare durante l'uso.
- Al termine Linux controlla il filesystem e i contenuti; la partizione vicina deve essere intatta.

Nello stesso scenario, senza virtualizzazione hardware e con programmi non ottimizzati, scrivere e rendere permanenti 3 MiB ha richiesto 1,6 secondi, rileggerli 0,9. Sono tempi per confrontare le scelte, non per prevedere l'hardware reale.

## Limiti attuali

- Una richiesta alla volta per filesystem.
- Nessuna notifica dei cambiamenti e nessun limite di spazio per programma: chi può scrivere può riempire il disco.
- NOVA legge e crea tabelle GPT, ma nessun programma le modifica ancora.
