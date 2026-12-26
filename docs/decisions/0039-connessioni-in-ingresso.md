# 0039 — Connessioni in ingresso

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.6; decisioni [0030](0030-permessi.md), [0036](0036-permesso-di-rete.md) e [0037](0037-rete-nella-libreria-standard.md)

## Contesto

Un programma in ascolto si espone a chiunque sia sulla rete. La specifica lascia da definire se il traffico in ingresso sia bloccato in partenza.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Permesso | **Separato, `connessioni-in-ingresso`, da chiedere sempre** | Scaricare un aggiornamento e farsi raggiungere sono rischi diversi, e quasi nessuna applicazione ha bisogno del secondo |
| | Compreso in `rete` | Una domanda in meno, ma l'utente non saprebbe che cosa concede |
| Dove si applica | **Nel servizio di rete, per ogni canale** | Il canale consegnato all'applicazione può solo perdere diritti |
| Consegna delle connessioni | **Messaggi su un canale per ogni porta** | Più thread possono attendere insieme; chiudere il canale basta per smettere |
| Indirizzo locale | **Solo quello del computer o `0.0.0.0`, che si equivalgono** | C'è una sola scheda |

## Decisione

Il traffico in ingresso è bloccato in partenza: lo riceve solo un'applicazione con entrambi i permessi, `rete` e `connessioni-in-ingresso`. Il resto è descritto in [Servizio di rete](../network/servizio-di-rete.md).

## Conseguenze

- Il permesso vale per qualsiasi porta e per chiunque sia sulla rete. Regole più precise restano al firewall.
- I servizi di sistema collegati dal gestore possono ascoltare. Oggi nessuno lo fa.

## Verifica

`cargo nova run --scenario permessi`: senza il secondo permesso l'applicazione riceve `PermissionDenied`; con il permesso serve tre visitatori insieme.
