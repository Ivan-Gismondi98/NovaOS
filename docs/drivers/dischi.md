# Dischi

Un disco è una sequenza di settori da 512 byte. Chi lo usa parla sempre lo stesso protocollo, `drivers/nova-block`, qualunque sia il driver. `drivers/nova-disk-driver` serve i dischi NVMe e il disco virtuale VirtIO di QEMU, ognuno con il proprio processo; `drivers/nova-sata-driver` serve quelli [SATA](#dischi-sata) e `drivers/nova-usb-driver` quelli [USB](usb.md#dischi), un processo per ogni controller. Client, memoria e parti sono in comune, in `drivers/nova-disk-server`. I programmi possono usare `drivers/nova-block-client`, che divide le richieste e scambia i dati. Le scelte e i motivi sono nelle decisioni [0015](../decisions/0015-dispositivi-a-blocchi.md), [0017](../decisions/0017-trasferimenti-dei-dischi.md), [0023](../decisions/0023-parti-dei-dischi.md), [0088](../decisions/0088-dischi-nvme.md) e [0112](../decisions/0112-dischi-sata.md).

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

## Settori da 4096 byte

Alcuni dischi NVMe e USB trasferiscono solo settori da 4096 byte. Nel protocollo l'unità resta di 512 byte, e la descrizione del disco dice quanti se ne trasferiscono insieme (`block`, 1 oppure 8):

- il driver rifiuta le richieste e le parti che non comprendono settori interi;
- `drivers/nova-block-client` completa da sé le richieste più piccole: per scrivere legge il resto del settore e lo riscrive com'era;
- la tabella delle partizioni conta in settori del disco, e `nova-partition` converte le posizioni.

Su questi dischi non si può ancora installare il sistema. I motivi sono nella [decisione 0126](../decisions/0126-dischi-con-settori-grandi.md).

## Dischi NVMe

Il protocollo è in `drivers/nova-nvme`, che non dipende dal sistema. Il driver usa il primo spazio di dati del disco e lo rifiuta, scrivendo il motivo nel registro, se:

- i settori non sono da 512 o 4096 byte, o contengono altre informazioni;
- il controller non accetta pagine da 4096 byte.

Quando il sistema si chiude, il driver avvisa il disco e ne attende la conferma per mezzo secondo.

## Dischi SATA

Il protocollo è in `drivers/nova-ahci`, che non dipende dal sistema. Un controller può avere più dischi, al massimo sei insieme: chi li cerca chiede al driver, con il protocollo `nova_block::removable`, un canale verso ognuno.

Il driver ripristina il controller, attende i dischi collegati per 2 secondi al massimo e il loro avvio per 15. Lettori ottici, dischi senza posizioni di 48 bit e settori diversi da 512 byte vengono ignorati, con il motivo nel registro.

Se una richiesta non riesce:

- dopo un errore del disco, come un settore illeggibile, la porta viene fermata e riavviata;
- se il disco non risponde o il collegamento si è interrotto, il collegamento viene ripristinato e il driver controlla che il disco abbia ancora lo stesso modello, numero di serie e dimensione;
- altrimenti il disco si considera perso e i suoi canali si chiudono.

Un controller di solito non prevede un ripristino da parte del kernel: senza isolamento della memoria, un errore del driver lo rende inutilizzabile fino al riavvio. Vedere [Dispositivi](../kernel/dispositivi.md#fine-delluso).

## Prove

Su Linux: formato di richieste e risposte, anche errate. Per NVMe anche code, elenchi delle pagine, controller e formati non compatibili; per SATA registri delle porte, comandi, esiti e descrizioni non compatibili.

In QEMU, scenari `disco`, `disco-nvme` e `disco-sata`, con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) attivo:

- letture da uno a 2048 settori, 64 settori scritti in una richiesta e riletti, svuotamento;
- nessuna modifica alla memoria fuori dalla parte richiesta;
- settori inesistenti, posizioni e formati errati, un settore che il disco non riesce a leggere;
- memoria in sola lettura, assente, sostituita o già usata da un altro client;
- più collegamenti di quanti il driver ne accolga insieme: ogni chiusura libera posto e memoria;
- parti del disco: limiti, parti interne, posti che passano da un client a un altro;
- contenuto conservato con un nuovo driver;
- disco in sola lettura, tranne che per SATA;
- a macchina spenta, `nova-dev` confronta ogni settore dei due dischi con quello atteso.

Gli scenari `installazione-nvme` e `installazione-sata` avviano il sistema installato da un disco NVMe e da uno SATA.

Il recupero di un disco SATA che non risponde è stato provato accorciando temporaneamente l'attesa: il driver ripristina il collegamento e riconosce il disco. La prova non fa parte degli scenari, perché QEMU 8.2 si interrompe quando poi conclude la richiesta abbandonata.

Lo scenario `disco` riesce anche con il kernel ottimizzato e con 1 e 8 processori. Fallisce se il driver ignora la posizione dei dati o i diritti sulla memoria, o se non la scollega alla chiusura.

Tempi misurati in QEMU senza virtualizzazione hardware, con il kernel ottimizzato, in microsecondi per richiesta: 334 senza disco, 584 per un settore, 831 per 1 MiB. Servono a confrontare le scelte, non a prevedere l'hardware reale.

## Limiti attuali

- Una richiesta alla volta, al massimo di 1 MiB, o di 64 KiB per i dischi USB.
- Mancata alimentazione non simulata: la durata dopo lo svuotamento dipende dalla conferma del disco.
- NVMe e SATA provati solo con i dischi simulati da QEMU, mai con dischi veri.
- I dischi SATA collegati a sistema acceso non vengono riconosciuti, e alla chiusura non ricevono l'ordine di fermarsi. I dischi dello stesso controller si alternano, una richiesta alla volta.
- Mancano TRIM, settori da 4096 byte sui dischi SATA, cambio di dimensione, più spazi di dati NVMe.
- Lo svuotamento chiesto da un client riguarda tutto il disco.
