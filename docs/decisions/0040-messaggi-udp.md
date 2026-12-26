# 0040 — Messaggi UDP

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13; decisioni [0034](0034-protocolli-di-rete.md), [0035](0035-collocazione-della-rete.md) e [0039](0039-connessioni-in-ingresso.md)

## Contesto

Con UDP non ci sono connessioni: una porta aperta per inviare può anche ricevere, da chiunque.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi può scrivere a un programma senza `connessioni-in-ingresso` | **Solo gli indirizzi, con la loro porta, a cui ha scritto; gli ultimi 64** | Domande e risposte funzionano, il resto resta bloccato come per TCP |
| | Chiunque | Aprire una porta basterebbe a farsi raggiungere, senza permesso |
| | Nessuno | UDP servirebbe solo a inviare |
| Scambio dei messaggi | **La memoria condivisa delle connessioni** | Stesso codice e stesse cautele; un messaggio per ogni pacchetto riempirebbe la coda del canale |
| Destinatario assente dalla rete locale | **Scartare i suoi messaggi dopo due secondi, con una correzione a `smoltcp`** | `smoltcp` lo cercherebbe per sempre, fermando tutta la porta |
| | Una porta di `smoltcp` per ogni destinatario | Più memoria, e nessun modo di dire quale riceve |

## Decisione

`std::net::UdpSocket` funziona con IPv4, come descritto in [Servizio di rete](../network/servizio-di-rete.md). Senza `connessioni-in-ingresso` il programma non può scegliere la porta.

## Conseguenze

- Le risposte a un messaggio inviato a tutta la rete (broadcast) arrivano da indirizzi mai contattati: per riceverle serve il secondo permesso.
- Un rifiuto dell'altro computer non viene segnalato al programma, che deve prevedere un tempo massimo.
- La seconda correzione a `smoltcp` va riportata a ogni aggiornamento.

## Verifica

- `cargo test -p nova-net-protocol -p nova-net-stack`: confini dei messaggi, valori errati, destinatario assente.
- `cargo nova run --scenario permessi`: uso con `std::net`; un messaggio non richiesto arriva solo con il permesso.
