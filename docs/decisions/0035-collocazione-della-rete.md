# 0035 — Collocazione dei protocolli di rete

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.3, 13.10 e 13.12

## Contesto

La specifica chiede un confronto con misure prima di decidere se eseguire i protocolli TCP/IP nel kernel o in un servizio isolato.

## Alternative

| Alternativa | Vantaggi | Svantaggi |
|---|---|---|
| **Servizio isolato** | Un difetto nell'analisi dei pacchetti non raggiunge il kernel; si riavvia da solo; un solo punto in cui applicare i permessi | Due passaggi in più tra programma e scheda |
| Nel kernel | Meno passaggi | `smoltcp` leggerebbe dati scelti da estranei con ogni privilegio; un'interruzione ferma il computer |
| Nel programma che la usa | Nessun passaggio | Un solo programma alla volta può usare la scheda, senza controlli sulla rete |

## Misure

Eco TCP verso QEMU, senza virtualizzazione hardware, con tutto il codice ottimizzato; intervallo di quattro prove.

| | Nello stesso programma | Tramite il servizio |
|---|---|---|
| Andata e ritorno di un byte | 403-518 µs | 864-1338 µs |
| 256 KiB | 14,2-15,1 MiB al secondo | 6,9-7,6 MiB al secondo |
| Dopo un'interruzione forzata | Il programma termina | Rete di nuovo utilizzabile in 32-37 ms, compreso l'indirizzo |

**Limiti del confronto.** Non è stato scritto un prototipo nel kernel. Il riferimento è la terza alternativa, che non ha passaggi tra il programma e i protocolli: un kernel, a parità di driver, non dovrebbe fare molto meglio. I tempi di un'emulazione non prevedono quelli dell'hardware: qui un cambio di processo costa probabilmente molto più del normale. Le misure vanno ripetute con KVM e su una scheda vera.

## Decisione

Servizio isolato, `network/nova-network-service`. La latenza raddoppia, ma isolamento e riavvio sono requisiti della specifica e il costo si può ridurre senza cambiare collocazione.

- I dati passano da una memoria condivisa per ogni connessione, non da messaggi. Ci si segnala solo quando l'altra parte può essersi fermata.
- Ogni programma vede soltanto le proprie connessioni.
- Dopo un'interruzione le connessioni aperte si perdono: conservarle richiederebbe di fidarsi dello stato di un programma che si è appena guastato.

La scelta è reversibile: i programmi conoscono solo `nova-net-client`.

## Conseguenze

- Un'attesa accetta ora fino a 32 oggetti, prima 16: il servizio attende client, scheda e connessioni insieme.
- `nova-service` permette ai servizi di attendere altri oggetti e scadenze, e di consegnare handle.
- Le prestazioni con molte connessioni e reti veloci restano da misurare.

## Verifica

`cargo test --package nova-net-protocol`, `cargo test --package nova-net-stack` e scenario `rete`. Descrizione in [Servizio di rete](../network/servizio-di-rete.md).
