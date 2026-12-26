# Schede di rete

Una scheda di rete invia e riceve pacchetti Ethernet. Chi la usa parla sempre lo stesso protocollo, `drivers/nova-ethernet`, qualunque sia il driver. Oggi ne esiste uno, `drivers/nova-ethernet-driver`, per la scheda virtuale VirtIO di QEMU. I programmi usano `drivers/nova-ethernet-port`. Le scelte e i motivi sono nella decisione [0033](../decisions/0033-schede-di-rete.md).

Indirizzi IP, connessioni e nomi non spettano al driver: arriveranno con le prossime tappe della Fase 10. Nessuna scheda fisica è supportata.

## Uso

| Richiesta | Risposta |
|---|---|
| Descrizione | Indirizzo della scheda e stato del cavo in quel momento |
| Apertura | Una **porta**: memoria condivisa con due file di 64 pacchetti, una per direzione, e due eventi |

La porta è di un solo client alla volta; gli altri ricevono `BUSY`. Se lo stesso client ne apre un'altra, la precedente smette di funzionare. Quando il client chiude il canale, la porta torna libera.

Dopo l'apertura i pacchetti passano solo dalla porta, senza messaggi. Ogni pacchetto va da 14 a 1514 byte: destinatario, mittente, tipo e fino a 1500 byte di dati. Un evento avvisa il client che ci sono pacchetti o nuovo spazio, l'altro avvisa il driver; più segnali possono unirsi in uno.

La stessa memoria indica se il cavo è collegato e quante volte lo stato è cambiato. A ogni modifica il driver avvisa il client.

**Un pacchetto può andare perso**, come in ogni rete: succede se il client non legge abbastanza in fretta. In uscita invece il client si accorge che la fila è piena e può attendere.

## Sicurezza

- La scheda raggiunge solo la memoria del driver, mai quella del client. Con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) lo garantisce l'hardware.
- Client e driver tengono in memoria privata il proprio punto nelle file. Contatori e lunghezze scritti dall'altra parte si controllano prima dell'uso, su una copia.
- Un client che scrive valori impossibili perde la porta; il driver continua.
- Chi ha la porta vede **tutto** il traffico della scheda e può inviare qualsiasi pacchetto: spetterà solo al servizio di rete, mai a un'applicazione.

## Prove

Su Linux: ordine e contenuto delle file nelle due direzioni, contatori che ripartono da zero, contatori, lunghezze e descrizioni impossibili.

In QEMU, scenario `rete`, con una rete simulata che non raggiunge quella del computer:

- domanda e risposta sull'indirizzo del router, eco di pacchetti da 42 a 1514 byte con contenuto identico;
- 320 pacchetti inviati senza leggere le risposte: alcune si perdono, l'ordine resta e la scheda continua a funzionare;
- porta occupata, sostituita e lasciata a un altro client;
- richieste errate, contatori e lunghezze impossibili.

Nello scenario `permessi` QEMU scollega e ricollega il cavo.

Fallisce se il driver non controlla le lunghezze o concede la porta a due client.

## Limiti attuali

- Nessuna funzione della scheda per alleggerire il processore, e una copia per ogni pacchetto in ciascuna direzione.
- Nessun pacchetto oltre 1514 byte e nessuna VLAN.
