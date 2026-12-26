# Servizio di rete

`network/nova-network-service` è l'unico programma che usa la scheda di rete e i [protocolli TCP/IP](protocolli.md). Gli altri gli chiedono le connessioni tramite `network/nova-net-client`. I motivi e le misure sono nella decisione [0035](../decisions/0035-collocazione-della-rete.md).

Per ora il servizio funziona nelle prove, ma il sistema non lo avvia ancora: **le applicazioni non possono ancora usare la rete**.

## Come funziona

| Passaggio | Da che cosa passa |
|---|---|
| Configurazione della rete, richiesta di una connessione | Messaggi, `network/nova-net-protocol` |
| Dati di una connessione | Memoria condivisa: 32 KiB per direzione, più lo stato scritto dal servizio e le richieste scritte dal programma |
| Avvisi al servizio | Un evento, lo stesso per tutti i programmi |
| Avvisi al programma | Messaggi vuoti su un canale, che si chiude quando il servizio lascia la connessione o si interrompe |

Chi scrive segnala solo se la fila era vuota, chi legge solo se era piena: negli altri casi l'altra parte non può essersi fermata.

## Regole

- **Ciò che un programma scrive nella memoria condivisa non è affidabile.** Un valore impossibile chiude la sua connessione, e nient'altro.
- Al massimo 8 connessioni per programma e 16 in tutto.
- Una connessione lasciata dal programma invia i dati rimasti e poi si chiude, entro 60 secondi. Lo stesso accade quando il programma termina.
- Una connessione si chiude insieme al `Network` che l'ha aperta.
- Se il driver si ferma o non segue il protocollo il servizio termina con un errore, perché il gestore lo riavvii. Le connessioni aperte si perdono e i programmi lo vengono a sapere.

## Prove

Su Linux: messaggi e valori errati; dati nell'ordine giusto anche quando i contatori ripartono da zero; due thread che si fermano appena possono e si scambiano 20 milioni di byte, per escludere segnali persi.

In QEMU, scenario `rete`:

- indirizzo, eco TCP di un byte e di 256 KiB, fine della connessione, attesa scaduta, indirizzi non utilizzabili;
- limiti per programma e in tutto, e posti che si liberano;
- richieste e memorie errate, mentre un altro programma continua a usare la rete;
- servizio fermato e sostituito, poi driver chiuso.

## Limiti

- Solo connessioni TCP in uscita: mancano quelle in ingresso, UDP, i nomi e IPv6.
- Nessun permesso: chi riceve un canale può raggiungere qualsiasi indirizzo. Il controllo arriverà insieme al collegamento con il sistema.
- Il servizio non reagisce ancora quando si scollega il cavo.
