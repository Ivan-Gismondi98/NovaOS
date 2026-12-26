# 0034 — Libreria per i protocolli di rete

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.3, 13.4, 13.10 e 13.12

## Contesto

La specifica indica `smoltcp` come candidata e chiede di verificarla prima dell'adozione. Questa decisione riguarda solo la libreria. **Dove eseguirla**, nel kernel o in un servizio isolato, resta aperto: la specifica chiede prima un confronto con misure.

## Alternative

| Alternativa | Vantaggi | Svantaggi |
|---|---|---|
| **`smoltcp` 0.14.0** | In Rust, senza libreria standard, pubblicata nell'agosto 2026 e aggiornata con regolarità; indipendente da sistema e orologio, quindi si prova bene | Pensata per dispositivi piccoli: niente conferme selettive in invio, prestazioni inferiori ai sistemi maturi |
| lwIP | Molto diffusa | In C: contraria alla regola del solo Rust |
| Scrivere i protocolli da zero | Controllo completo | TCP richiede anni per diventare affidabile; più difetti di sicurezza |

## Decisione

`smoltcp`, dietro l'interfaccia di `nova-net-stack`: il resto del sistema non ne conosce i tipi, tranne gli stati di una connessione, e la si potrà sostituire.

| Verifica richiesta | Esito |
|---|---|
| Licenza | 0BSD; dipendenze MIT, Apache-2.0, 0BSD o Unlicense. Voci nell'[inventario](../../LICENSES/README.md) |
| Codice `unsafe` | Vietato in `smoltcp`, tranne che per l'accesso alle schede di Linux, che non si usa; presente nella dipendenza `heapless` |
| Vulnerabilità note | Nessuna trovata con una ricerca sul web; l'archivio RustSec non è raggiungibile da questo ambiente e va consultato |
| IPv6 | Disponibile, compreso l'indirizzo automatico; si attiverà nella seconda fase della rete |
| Protocolli mancanti | DHCPv6 e connessioni cifrate |
| Pacchetti malformati | Nessuna interruzione su 200 milioni, dopo aver escluso i router impossibili |

Funzioni attive: Ethernet, IPv4, DHCP, TCP con controllo della congestione Reno, UDP. L'alternativa Cubic usa calcoli con la virgola, più lenti senza registri vettoriali.

## Conseguenze

- La generazione dei numeri iniziali TCP di `smoltcp` non è adatta alla sicurezza e va sostituita.
- Un indirizzo impossibile può interrompere la libreria: ogni valore va controllato prima di consegnarglielo.

## Verifica

`cargo test --package nova-net-stack` e scenario `rete`. Descrizione in [Protocolli di rete](../network/protocolli.md).
