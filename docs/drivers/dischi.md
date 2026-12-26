# Dischi

Un disco è una sequenza di settori da 512 byte. Chi lo usa parla sempre lo stesso protocollo, `drivers/nova-block`, qualunque sia il driver. `drivers/nova-disk-driver` serve i dischi NVMe e il disco virtuale VirtIO di QEMU, ognuno con il proprio processo; `drivers/nova-usb-driver` serve quelli [USB](usb.md#dischi). Client, memoria e parti sono in comune, in `drivers/nova-disk-server`. I programmi possono usare `drivers/nova-block-client`, che divide le richieste e scambia i dati. Le scelte e i motivi sono nelle decisioni [0015](../decisions/0015-dispositivi-a-blocchi.md), [0017](../decisions/0017-trasferimenti-dei-dischi.md), [0023](../decisions/0023-parti-dei-dischi.md) e [0088](../decisions/0088-dischi-nvme.md).

I dati passano direttamente tra il disco e una [memoria condivisa](../kernel/memoria-condivisa.md) del client: né il driver né il kernel li copiano. Partizioni e filesystem spettano al [servizio dei file](../storage/servizio-dei-file.md).

## Richieste

| Richiesta | Effetto |
|---|---|
| Descrizione | Restituisce numero di settori, massimo per richiesta e sola lettura |
| Collegamento | Consegna al driver la memoria per le richieste successive, al posto della precedente |
| Lettura | Copia settori consecutivi in un punto della memoria |
| Scrittura | Copia nei settori una parte della memoria |
| Svuotamento | Rende permanenti le scritture già confermate |
| Parte | Crea un canale limitato ad alcuni settori consecutivi |
| Protezione | Da ora il canale, e quelli che se ne ottengono, consentono solo di leggere. Non si può annullare |

Ogni client ha una sola memoria collegata, che un altro client non può usare. La posizione dei dati è multipla di 512 byte. Per leggere dal disco l'handle deve consentire la scrittura in memoria; per scrivere sul disco basta la lettura. Durante una richiesta il client non deve toccare la parte interessata.

Una scrittura confermata può trovarsi ancora nella memoria del disco. **Solo lo svuotamento la rende permanente.**

| Esito negativo | Significato |
|---|---|
| `REFUSED` | Settori inesistenti, disco in sola lettura, memoria assente, troppo piccola, oltre 4 MiB o senza i diritti, formato errato |
| `FAILED` | Il disco ha segnalato un errore. Il contenuto della destinazione è incerto: memoria dopo una lettura, settori dopo una scrittura |
| Canale chiuso | Il driver si è interrotto: serve un nuovo collegamento. Una scrittura senza risposta può essere avvenuta oppure no, e si può ripetere |

## Parti di un disco

Chi raggiunge un disco può chiedere un canale limitato a una sua parte, per esempio una partizione, e consegnarlo a un altro programma.

- Chi lo riceve vede quella parte come un disco intero, che inizia dal settore zero. Il driver rifiuta tutto il resto.
- Da una parte se ne può ottenere solo una più piccola.
- Un canale protetto dalla scrittura resta tale, e così ogni parte ottenuta da quello.
- Il limite resta anche se chi l'ha concesso chiude il proprio canale.
- Ogni canale occupa uno degli otto posti del driver. Se sono finiti la richiesta è rifiutata.

## Dischi NVMe

Il protocollo è in `drivers/nova-nvme`, che non dipende dal sistema. Il driver usa il primo spazio di dati del disco e lo rifiuta, scrivendo il motivo nel registro, se:

- i settori non sono da 512 byte o contengono altre informazioni;
- il controller non accetta pagine da 4096 byte.

Quando il sistema si chiude, il driver avvisa il disco e ne attende la conferma per mezzo secondo.

## Prove

Su Linux: formato di richieste e risposte, anche errate. Per NVMe anche code, elenchi delle pagine, controller e formati non compatibili.

In QEMU, scenari `disco` e `disco-nvme`, con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) attivo:

- letture da uno a 2048 settori, 64 settori scritti in una richiesta e riletti, svuotamento;
- nessuna modifica alla memoria fuori dalla parte richiesta;
- settori inesistenti, posizioni e formati errati, un settore che il disco non riesce a leggere;
- memoria in sola lettura, assente, sostituita o già usata da un altro client;
- più collegamenti di quanti il driver ne accolga insieme: ogni chiusura libera posto e memoria;
- parti del disco: limiti, parti interne, posti che passano da un client a un altro;
- contenuto conservato con un nuovo driver;
- disco in sola lettura;
- a macchina spenta, `nova-dev` confronta ogni settore dei due dischi con quello atteso.

Lo scenario `installazione-nvme` avvia il sistema installato da un disco NVMe.

Lo scenario `disco` riesce anche con il kernel ottimizzato e con 1 e 8 processori. Fallisce se il driver ignora la posizione dei dati o i diritti sulla memoria, o se non la scollega alla chiusura.

Tempi misurati in QEMU senza virtualizzazione hardware, con il kernel ottimizzato, in microsecondi per richiesta: 334 senza disco, 584 per un settore, 831 per 1 MiB. Servono a confrontare le scelte, non a prevedere l'hardware reale.

## Limiti attuali

- Una richiesta alla volta, al massimo di 1 MiB, o di 64 KiB per i dischi USB.
- Mancata alimentazione non simulata: la durata dopo lo svuotamento dipende dalla conferma del disco.
- NVMe provato solo con il disco simulato da QEMU, mai con uno vero.
- Mancano TRIM, settori da 4096 byte, cambio di dimensione, più spazi di dati NVMe e dischi SATA.
- Lo svuotamento chiesto da un client riguarda tutto il disco.
