# 0326 — File osservati, sveglie, prese con un nome e scelta di una cartella per i programmi Linux

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha approvato la tappa, per RSCode; le scelte tecniche sono dell'autore
- **Riferimenti:** decisioni [0322](0322-portale-per-scegliere-un-file.md) e [0323](0323-programmi-che-collaborano.md)

## Contesto

RSCode avvia un secondo programma per le estensioni e gli parla con una presa che ha un nome. Osserva con `inotify` impostazioni, estensioni e file aperti: senza, metà delle sue parti non partiva. Anche altri editor e strumenti ne hanno bisogno.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Prese con un nome | Chi offre una presa crea una coda del kernel; i processi che avvia ricevono il nome e il modo di raggiungerla | Nessun registro in comune, e un'applicazione non può scoprire le prese di un'altra |
| Collegamento | Chi si collega crea una coppia e ne invia un capo attraverso la coda | Usa ciò che c'è già: il kernel non cambia |
| File osservati | Il traduttore confronta cartelle, dimensioni e date, circa una volta al secondo | Il servizio dei file non avvisa dei cambiamenti. Quando lo farà, cambierà solo questa parte |
| Costo dei confronti | Al massimo 5 millisecondi per volta e un ventesimo del tempo | Un programma che osserva migliaia di file resta fluido, e scopre i cambiamenti più tardi |
| Sveglie | `timerfd` con lo stesso orologio delle altre attese | Nessuna risorsa in più |
| Scelta di una cartella | La finestra di sistema mostra le cartelle dei documenti, e si sceglie quella aperta | Un editor lavora su una cartella. Come per i file, la risposta arriva solo a chi ha già il permesso di usare i documenti |
| Processore imitato | Se il processore è quello imitato da QEMU, Mesa non riceve le istruzioni AVX2 | Quella versione sbaglia `vpgatherdd`: sfumature inventate, e RSCode che si interrompeva. Su un processore vero, o con KVM, non cambia niente |

## Pacchetti più grandi

Quello di RSCode contiene circa dodicimila file. Un pacchetto può ora averne 16.384, e il suo elenco occupare poco meno di 2 MiB. Le applicazioni Linux che dichiarano quanta memoria usano possono avviare 112 thread.

## Alternative

- **Avvisi dal servizio dei file.** È la soluzione migliore, ma richiede una coda di avvisi per ogni cartella concessa e una regola per chi non li legge. Merita una decisione a parte.
- **`inotify` che non avvisa mai.** I programmi partirebbero, ma mostrerebbero file vecchi senza saperlo.
- **Un processo che registra i nomi.** Servirebbe anche a chi non ha avviato nessuno, ma sarebbe un servizio in più da proteggere.

## Limiti

- Una presa si raggiunge solo dal processo che l'ha offerta e da quelli che ha avviato dopo `bind`.
- `inotify` non segnala letture, aperture e permessi. Uno spostamento tra due cartelle osservate appare come un file eliminato e uno creato.
- Un file cambiato due volte nello stesso secondo, con la stessa lunghezza, può sembrare uguale: le date hanno la precisione di un secondo.

## Verifica

Le prove `compat/nova-linux-test/src/news.rs` e `shared.rs` riescono su Linux e in NOVA OS con lo scenario `linux`. Lo scenario `rscode` apre una cartella dalla finestra di sistema, avvia le estensioni, modifica un file e lo rilegge dal disco.
