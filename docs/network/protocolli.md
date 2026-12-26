# Protocolli di rete

`network/nova-net-stack` realizza i protocolli TCP/IP sopra una [scheda di rete](../drivers/schede-di-rete.md). Usa la libreria `smoltcp`: scelta e motivi sono nella decisione [0034](../decisions/0034-protocolli-di-rete.md).

Per ora è una libreria, provata ma non ancora collegata al sistema: **le applicazioni non possono ancora usare la rete**. Dove eseguirla, e come i programmi la useranno, sono le prossime tappe.

## Che cosa offre

| Funzione | Stato |
|---|---|
| Ethernet, ARP, IPv4 con ricomposizione dei pacchetti divisi, risposta a `ping` | Sì |
| Indirizzo automatico (DHCP), con rinnovo e scadenza | Sì |
| Connessioni TCP in uscita e in ingresso | Sì |
| Messaggi UDP, fino a 1472 byte | Sì |
| Traduzione dei nomi (DNS), IPv6, indirizzo impostato a mano, più schede | Non ancora |

Nulla avviene da solo: chi usa la libreria la chiama quando arriva un pacchetto o quando scade il tempo che essa indica. Per questo le prove possono simulare rete e orologio.

## Regole

- Senza un indirizzo nessuna connessione parte. Quando l'indirizzo cambia o scade, quelle aperte si chiudono.
- **Ciò che arriva dalla rete non è affidabile.** Indirizzo, router e servizi dei nomi proposti da DHCP si usano solo se possono appartenere a un computer; il router deve stare nella rete locale.
- Una connessione senza risposte finisce dopo 60 secondi.
- Al massimo 128 tra connessioni e porte, con 32 KiB per direzione per ogni connessione TCP. Una porta in ascolto tiene in attesa fino a quattro connessioni.
- A ogni chiamata si elaborano al massimo 64 pacchetti: un traffico continuo non blocca il resto.

## Prove

Su Linux, con una rete e un orologio simulati:

- indirizzo ricevuto, rinnovato, scaduto e ripreso; indirizzi e router impossibili;
- 200.000 byte inviati e ricevuti uguali, anche perdendo un pacchetto su 13;
- connessioni in ingresso, rifiutate, senza risposta, verso un computer che non esiste; porte già in uso; troppe connessioni;
- confini dei messaggi UDP;
- 40.000 pacchetti alterati, troncati o ripetuti, con i codici di controllo ricalcolati. Una volta sola ne sono stati provati 200 milioni.

L'ultima prova ha trovato un difetto: un server DHCP ostile che indicava un router impossibile, come `0.0.0.0`, interrompeva il programma. Il controllo descritto sopra lo impedisce e ha una prova propria.

In QEMU, scenario `rete`: indirizzo ricevuto dal router simulato, connessione TCP ed eco di 256 KiB.

## Limiti

- I numeri iniziali delle connessioni TCP partono da un valore casuale, ma la formula che li genera non è adatta alla sicurezza: chi ne osserva alcuni può prevedere gli altri. Va corretto prima di usare reti non fidate. I dati importanti dovranno comunque viaggiare cifrati.
- I pacchetti in uscita non vengono mai divisi.
