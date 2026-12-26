# 0042 — Collegamenti tra programmi dello stesso computer

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13 e roadmap, Fase 10; decisioni [0036](0036-permesso-di-rete.md), [0037](0037-rete-nella-libreria-standard.md) e [0039](0039-connessioni-in-ingresso.md)

## Contesto

Molti programmi, soprattutto gli strumenti di sviluppo, si parlano con `localhost`. Finora la richiesta era rifiutata.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Percorso dei dati | **Gli stessi protocolli, senza passare dalla scheda** | Stesso comportamento, stessi limiti e un solo codice da verificare |
| | Copia diretta tra i due programmi | Più veloce, ma chiusure, attese ed errori andrebbero realizzati una seconda volta |
| Permesso per collegarsi | **Lo stesso `rete`** | Un programma locale può a sua volta comunicare con l'esterno: collegarsi non è innocuo |
| Permesso per attendere su `127.0.0.1` e `::1` | **Lo stesso `rete`** | Gli altri computer non possono arrivarci |
| | Anche `connessioni-in-ingresso` | Chiederebbe all'utente un consenso che parla di altri computer |
| Nome di un sito che indica questo computer | **Indirizzo scartato** | Un sito ostile potrebbe far collegare un programma ai servizi locali |

## Decisione

`127.0.0.1`, `::1` e gli indirizzi del computer collegano i suoi programmi, anche senza rete.

## Conseguenze

- Un'applicazione con il permesso `rete` può raggiungere ogni programma in attesa su questo computer. Chi attende deve controllare chi si collega, come su ogni altro sistema.
- Attendere su `127.0.0.1` occupa la porta anche per `0.0.0.0` e viceversa.
- Una quarta correzione a `smoltcp`.
- Il servizio si richiama subito quando qualcosa arriva dopo l'ultimo controllo. Senza, una connessione già pronta poteva attendere secondi: succedeva sempre con `localhost`, di rado anche con la rete.

## Verifica

- `cargo test -p nova-net-stack`: scambio con sé stessi, con e senza rete, e pacchetti falsi dalla rete.
- `cargo nova run --scenario permessi`: un'applicazione senza `connessioni-in-ingresso` usa `localhost` e `::1` con `std::net`.
