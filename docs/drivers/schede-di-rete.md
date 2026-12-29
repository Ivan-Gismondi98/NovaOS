# Schede di rete

Una scheda di rete invia e riceve pacchetti Ethernet. Chi la usa parla sempre lo stesso protocollo, `drivers/nova-ethernet`, qualunque sia il driver. Oggi ne esiste uno, `drivers/nova-ethernet-driver`, con una parte per ogni [famiglia di schede](#schede-riconosciute). I programmi usano `drivers/nova-ethernet-port`. Le scelte e i motivi sono nelle decisioni [0033](../decisions/0033-schede-di-rete.md), [0181](../decisions/0181-schede-di-rete-intel.md) e [0290](../decisions/0290-schede-di-rete-realtek.md).

Le schede Wi-Fi hanno un protocollo e un driver a parte: vedere [Wi-Fi](../network/wifi.md#scheda-realtek).

Indirizzi IP, connessioni e nomi non spettano al driver, ma al [servizio di rete](../network/servizio-di-rete.md).

## Schede riconosciute

| Scheda | Numero PCI | Dove si trova | Provata |
|---|---|---|---|
| VirtIO 1.x | `1af4:1041` | Macchine virtuali | In QEMU |
| Intel 82574L | `8086:10d3` | Computer fissi e industriali, schede aggiuntive | Solo simulata da QEMU |
| Intel 82576 | `8086:10c9` | Server | Solo simulata da QEMU |
| Realtek 8139C+ | `10ec:8139`, dalla revisione 20 | Computer dei primi anni 2000 | Solo simulata da QEMU |
| Realtek RTL8111, 8168 e 8411 | `10ec:8168` e `10ec:8161` | Quasi tutte le schede madri e molti portatili | **No**, solo su Linux con registri simulati |
| Realtek RTL8101 e 8106 | `10ec:8136` | Portatili | No, come sopra |
| Realtek RTL8169 e 8110 | `10ec:8169` e `10ec:8167` | Computer dal 2003 al 2008 circa | No, come sopra |

Registri e code delle schede Intel sono in `drivers/nova-intel-ethernet`, che si prova anche su Linux. All'avvio il driver ferma la scheda, la ripristina e ne legge l'indirizzo dalla memoria permanente. Poi, se il cavo risulta scollegato, le fa concordare la velocità con l'altro capo: una scheda vera impiega alcuni secondi.

Quelli delle schede Realtek sono in `drivers/nova-realtek-ethernet`. Il driver legge dalla scheda il modello esatto e lascia ferma una scheda che non conosce. Se la scheda non offre interrupt MSI, il driver la controlla ogni millisecondo durante l'uso e ogni 10 a riposo.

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

Gli scenari `rete-intel`, `rete-intel-server` e `rete-realtek` ripetono le stesse prove con le altre schede.

Nello scenario `permessi` QEMU scollega e ricollega il cavo.

Fallisce se il driver non controlla le lunghezze o concede la porta a due client.

## Limiti attuali

- Nessuna scheda fisica è mai stata provata. Le famiglie Realtek più diffuse non hanno una versione simulata, quindi la prima prova sarà su un computer vero. Mancano Intel I217, I219 e I225, e Realtek RTL8125.
- Sulle schede Realtek il driver non carica microcodice: su alcune revisioni il collegamento può essere più lento o meno stabile.
- Nessuna funzione della scheda per alleggerire il processore, e una copia per ogni pacchetto in ciascuna direzione.
- Nessun pacchetto oltre 1514 byte e nessuna VLAN.
