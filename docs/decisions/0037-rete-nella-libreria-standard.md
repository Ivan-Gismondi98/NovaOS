# 0037 — Rete nella libreria standard di Rust

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, REV16; decisioni [0022](0022-libreria-standard.md), [0035](0035-collocazione-della-rete.md) e [0036](0036-permesso-di-rete.md)

## Contesto

I programmi Rust ordinari usano la rete con `std::net`. Deve funzionare senza modificarli e senza dare la rete a chi non ne ha il permesso.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Accesso al servizio | **Canale ricevuto all'avvio, preso al primo uso** | Vale il permesso già esistente; senza canale l'errore è `PermissionDenied` |
| | Un servizio raggiungibile da tutti | Aggirerebbe il permesso |
| Più thread sulla stessa connessione | **Un solo thread attende sul canale e poi avvisa gli altri** | Nessun oggetto del kernel in più: ogni connessione ne usa già tre |
| | Un canale per direzione | Un quarto oggetto: 16 connessioni esaurirebbero i 64 del servizio |
| Svegliare chi attende con `shutdown` | **Il programma chiede al servizio un segnale** | Come sopra; costa un passaggio in un caso raro |
| Chi non risponde e chi rifiuta | **`std` rinuncia dopo 50 secondi, prima dei 60 del servizio** | Gli errori restano distinti (`TimedOut` e `ConnectionRefused`) senza cambiare i protocolli |
| Tempo scaduto in lettura e scrittura | **`TimedOut`** | Rust ammette anche `WouldBlock`, che qui indica solo le operazioni senza attesa |
| Programmi avviati con `Command` | **Non ricevono la rete** | Come gli altri servizi; da rivedere con il terminale |

## Decisione

`TcpStream` funziona per le connessioni in uscita. `TcpListener`, `UdpSocket`, i nomi (decisione [0038](0038-nomi-di-rete.md)) e IPv6 seguiranno, e fino ad allora danno un errore.

I pacchetti destinati a questo stesso computer (`127.0.0.0/8`) non escono più sulla rete: la richiesta è rifiutata.

## Conseguenze

- La libreria standard contiene anche `nova-net-client`, `nova-net-protocol` e `nova-ethernet`.
- Manca la comunicazione tra programmi dello stesso computer tramite `localhost`.
- Se il servizio di rete si interrompe, il programma deve ripartire per usarla di nuovo.

## Verifica

`cargo nova run --scenario permessi`: l'applicazione con il permesso usa solo `std::net`; senza permesso riceve `PermissionDenied`.
