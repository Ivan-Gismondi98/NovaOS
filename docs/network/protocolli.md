# Protocolli di rete

`network/nova-net-stack` realizza i protocolli TCP/IP sopra una [scheda di rete](../drivers/schede-di-rete.md). Usa la libreria `smoltcp`, con alcune [correzioni](../../third_party/README.md): scelta e motivi sono nelle decisioni [0034](../decisions/0034-protocolli-di-rete.md), [0038](../decisions/0038-nomi-di-rete.md) e [0041](../decisions/0041-ipv6.md).

È una libreria: la esegue il [servizio di rete](servizio-di-rete.md), a cui i programmi chiedono le connessioni.

## Che cosa offre

| Funzione | Stato |
|---|---|
| Ethernet, ARP, IPv4 con ricomposizione dei pacchetti divisi, risposta a `ping` | Sì |
| IPv6, con ricerca dei computer vicini | Sì |
| Indirizzo automatico, con rinnovo e scadenza: DHCP per IPv4, annunci dei router (SLAAC) per IPv6 | Sì |
| Connessioni TCP in uscita e in ingresso | Sì |
| Messaggi UDP, fino a 1472 byte, 1452 con IPv6 | Sì |
| Traduzione dei nomi (DNS) in indirizzi IPv4 e IPv6, al massimo 8 per tipo, con i traduttori indicati da DHCP o dai router IPv6 | Sì |
| Indirizzo impostato a mano, più schede, DHCPv6, multicast | Non ancora |

Nulla avviene da solo: chi usa la libreria la chiama quando arriva un pacchetto o quando scade il tempo che essa indica. Per questo le prove possono simulare rete e orologio.

## Regole

- Senza un indirizzo nessuna connessione parte. Quando l'indirizzo cambia o scade, quelle aperte si chiudono.
- **Ciò che arriva dalla rete non è affidabile.** Indirizzo, router e servizi dei nomi proposti da DHCP si usano solo se possono appartenere a un computer; il router deve stare nella rete locale. Per IPv6 si accettano al massimo due reti, da 64 bit.
- La parte dell'indirizzo IPv6 scelta dal computer è casuale e cambia a ogni avvio: non permette di riconoscerlo su reti diverse.
- I nomi si chiedono prima ai traduttori IPv4, poi a quelli IPv6: quattro in tutto, finché sono validi.
- Tra gli indirizzi di un nome quelli IPv4 vengono prima, se il computer ne ha uno.
- Una connessione senza risposte finisce dopo 60 secondi. Lo stesso tempo ha per concludersi quella che il programma ha lasciato.
- Numeri iniziali TCP, numeri e porte delle domande DNS vengono da un generatore ChaCha20 con 32 byte casuali: vederne alcuni non permette di prevedere gli altri.
- Un pacchetto per questo stesso computer (`127.0.0.1`, `::1` o un suo indirizzo) non passa dalla scheda. Uno arrivato dalla rete che usa `127.0.0.0/8` o `::1` è falso e si scarta, come questi indirizzi nelle risposte DNS e DHCP.
- Al massimo 128 tra connessioni e porte, con 32 KiB per direzione per ogni connessione TCP. Se il computer è lontano e i dati sono molti [crescono da sole](../decisions/0402-connessioni-con-computer-lontani.md), fino a 1 MiB per direzione e 8 MB in tutto. Una porta in ascolto tiene in attesa fino a quattro connessioni.
- A ogni chiamata si elaborano al massimo 64 pacchetti: un traffico continuo non blocca il resto.

## Prove

Su Linux, con la rete di `network/nova-net-simulator` e un orologio simulato:

- indirizzo ricevuto, rinnovato, scaduto e ripreso; indirizzi e router impossibili, anche IPv6;
- 200.000 byte inviati e ricevuti uguali, anche perdendo un pacchetto su 13;
- cinque milioni di byte da un computer lontano 100 millisecondi in 1,5 secondi, e in 16 se le connessioni non possono crescere; dati uguali anche perdendo pacchetti mentre crescono;
- indirizzi della rete locale distinti da quelli di Internet e dal computer stesso;
- connessioni in ingresso, anche con richieste ripetute o false, rifiutate, senza risposta, verso un computer che non esiste; porte già in uso; troppe connessioni;
- confini dei messaggi UDP, e un destinatario assente che non ferma gli altri;
- cavo ricollegato alla stessa rete, a un'altra o a una che non risponde;
- un computer che comunica con sé stesso, anche senza rete, e altri che fingono di esserlo;
- nomi su una rete con il solo IPv6, anche con un traduttore raggiungibile solo sul cavo, e traduttori impossibili o scaduti;
- nomi con uno o più indirizzi, che ne indicano altri, inesistenti, senza risposta o errati; traduzioni interrotte dalla perdita dell'indirizzo;
- 40.000 pacchetti alterati, troncati o ripetuti, con i codici di controllo ricalcolati. Con IPv6 ne sono stati provati, una volta sola, 250 milioni, e altri 200 milioni dopo aver aggiunto i traduttori IPv6.

L'ultima prova ha trovato due difetti di `smoltcp`, che interrompevano il programma: un router impossibile indicato da un server DHCP ostile, come `0.0.0.0`, e un annuncio IPv6 con una rete di oltre 128 bit. Entrambi sono corretti e hanno una prova propria.

In QEMU, scenario `rete`: indirizzo ricevuto dal router simulato, connessione TCP ed eco di 256 KiB.

## Limiti

- Nulla è cifrato: chi si trova sul percorso legge e può falsificare dati e risposte DNS. I dati importanti devono viaggiare cifrati.
- Una risposta DNS troppo lunga per un messaggio UDP non viene chiesta di nuovo con TCP, e le risposte non si conservano.
- I pacchetti in uscita non vengono mai divisi, e non si scoprono i percorsi che ne accettano solo di più piccoli: con IPv6 una connessione può bloccarsi.
