# Protocolli di rete

`network/nova-net-stack` realizza i protocolli TCP/IP sopra una [scheda di rete](../drivers/schede-di-rete.md). Usa la libreria `smoltcp`, con una [correzione](../../third_party/README.md): scelta e motivi sono nelle decisioni [0034](../decisions/0034-protocolli-di-rete.md) e [0038](../decisions/0038-nomi-di-rete.md).

È una libreria: la esegue il [servizio di rete](servizio-di-rete.md), a cui i programmi chiedono le connessioni.

## Che cosa offre

| Funzione | Stato |
|---|---|
| Ethernet, ARP, IPv4 con ricomposizione dei pacchetti divisi, risposta a `ping` | Sì |
| Indirizzo automatico (DHCP), con rinnovo e scadenza | Sì |
| Connessioni TCP in uscita e in ingresso | Sì |
| Messaggi UDP, fino a 1472 byte | Sì |
| Traduzione dei nomi (DNS) in indirizzi IPv4, al massimo 8 per nome | Sì |
| IPv6, indirizzo impostato a mano, più schede | Non ancora |

Nulla avviene da solo: chi usa la libreria la chiama quando arriva un pacchetto o quando scade il tempo che essa indica. Per questo le prove possono simulare rete e orologio.

## Regole

- Senza un indirizzo nessuna connessione parte. Quando l'indirizzo cambia o scade, quelle aperte si chiudono.
- **Ciò che arriva dalla rete non è affidabile.** Indirizzo, router e servizi dei nomi proposti da DHCP si usano solo se possono appartenere a un computer; il router deve stare nella rete locale.
- Una connessione senza risposte finisce dopo 60 secondi. Lo stesso tempo ha per concludersi quella che il programma ha lasciato.
- Numeri iniziali TCP, numeri e porte delle domande DNS vengono da un generatore ChaCha20 con 32 byte casuali: vederne alcuni non permette di prevedere gli altri.
- Un pacchetto per questo stesso computer (`127.0.0.0/8`) non esce sulla rete.
- Al massimo 128 tra connessioni e porte, con 32 KiB per direzione per ogni connessione TCP. Una porta in ascolto tiene in attesa fino a quattro connessioni.
- A ogni chiamata si elaborano al massimo 64 pacchetti: un traffico continuo non blocca il resto.

## Prove

Su Linux, con la rete di `network/nova-net-simulator` e un orologio simulato:

- indirizzo ricevuto, rinnovato, scaduto e ripreso; indirizzi e router impossibili;
- 200.000 byte inviati e ricevuti uguali, anche perdendo un pacchetto su 13;
- connessioni in ingresso, rifiutate, senza risposta, verso un computer che non esiste; porte già in uso; troppe connessioni;
- confini dei messaggi UDP, e un destinatario assente che non ferma gli altri;
- nomi con uno o più indirizzi, che ne indicano altri, inesistenti, senza risposta o errati; traduzioni interrotte dalla perdita dell'indirizzo;
- 40.000 pacchetti alterati, troncati o ripetuti, con i codici di controllo ricalcolati. Una volta sola ne sono stati provati 200 milioni.

L'ultima prova ha trovato un difetto: un server DHCP ostile che indicava un router impossibile, come `0.0.0.0`, interrompeva il programma. Il controllo descritto sopra lo impedisce e ha una prova propria.

In QEMU, scenario `rete`: indirizzo ricevuto dal router simulato, connessione TCP ed eco di 256 KiB.

## Limiti

- Nulla è cifrato: chi si trova sul percorso legge e può falsificare dati e risposte DNS. I dati importanti devono viaggiare cifrati.
- Una risposta DNS troppo lunga per un messaggio UDP non viene chiesta di nuovo con TCP, e le risposte non si conservano.
- I pacchetti in uscita non vengono mai divisi.
