# Libreria standard di Rust

Un programma Rust ordinario, che usa solo `std`, può leggere e scrivere file, creare thread, avviare altri programmi e usare la rete su NOVA OS. Le scelte e i motivi sono nella [decisione 0022](../decisions/0022-libreria-standard.md).

```text
programma ── std ─┬─ nova-program ──── nova-rt ── kernel e servizio dei file
                  └─ nova-net-client ─ nova-rt ── servizio di rete
```

| Parte | Compito |
|---|---|
| `third_party/rust-std` | Modifiche alla libreria di Rust |
| `userland/nova-program` | Dati di avvio e accesso ai file, utili anche a chi avvia programmi |
| `network/nova-net-client` | Accesso al [servizio di rete](../network/servizio-di-rete.md) |
| `userland/nova-rt` | Chiamate al kernel |
| `userland/x86_64-unknown-nova.json`, `userland/aarch64-unknown-nova.json` | Descrizione del sistema per il compilatore, una per architettura |

La versione è quella di `rust-toolchain.toml`. `cargo nova run --scenario std` compila la libreria la prima volta e a ogni modifica, circa mezzo minuto, poi i programmi.

## Che cosa riceve un programma

Chi lo avvia gli consegna un canale con argomenti, variabili, cartelle, cartella corrente e flussi di ingresso, uscita ed errori. **Il programma ha soltanto questo.** Senza cartelle non raggiunge alcun file; con una cartella in sola lettura non la può modificare.

I programmi che avvia a sua volta ricevono le stesse cartelle, con gli stessi diritti, oppure meno, mai di più. I servizi non vengono trasmessi.

## Servizi

`std::os::nova::take_service(nome)` consegna, una volta sola, il canale verso un servizio che il programma ha ricevuto.

Un servizio dichiarato sul disco trova con il nome `gestore` il canale verso il [gestore dei servizi](../services/gestore-dei-servizi.md), e non riceve altri dati di avvio: apre le sue cartelle con la funzione qui sotto. Oggi lo fa la [voce](../decisions/0172-voce-italiana.md).

`std::os::nova::attach_folder(percorso, canale)` aggiunge una cartella arrivata dopo l'avvio, come quella di un [disco esterno](../storage/dischi-esterni.md), e `detach_folder` la toglie.

`std::os::nova::CommandExt` avvia un programma con meno diritti: `folder` indica le sole cartelle da concedere, `no_folders` nessuna, `service` un canale da consegnare, `max_threads` il numero massimo di thread, compresi quelli dei programmi che avvierà, `max_memory` la memoria, che si dimezza se non è disponibile, `share_memory` un limite di memoria da occupare solo quando serve, `signals` gli handle con cui avvisare i programmi di un livello di compatibilità, `in_background` una classe che cede il processore a chi si sta usando, `can_place` il permesso di tradurre [programmi per Linux](../compat/programmi-linux.md). Lo usa l'avvio delle [applicazioni](../services/permessi.md).

`std::os::nova::release_memory()` restituisce al sistema la memoria libera che il programma tiene per usarla di nuovo. Un blocco da 1 MiB in su torna al sistema appena si libera, senza chiamarla. `nova-ui` la usa quando la memoria sta finendo ([decisione 0289](../decisions/0289-applicazioni-che-liberano-memoria.md)).

Queste aggiunte alle funzioni di `std` sono provvisorie. I programmi ordinari non ne hanno bisogno.

## Rete

`std::net` funziona se chi avvia il programma gli ha consegnato il canale `rete`, cioè, per un'applicazione, se ne ha il [permesso](../services/permessi.md). Altrimenti l'errore è `PermissionDenied`. I motivi delle scelte sono nella [decisione 0037](../decisions/0037-rete-nella-libreria-standard.md).

- Più thread possono usare la stessa connessione, anche con `try_clone`.
- Senza il permesso `rete-locale`, collegarsi a un dispositivo della rete locale dà `PermissionDenied`; i messaggi UDP verso di lui si perdono.
- `TcpListener` richiede anche il permesso `connessioni-in-ingresso`; altrimenti `bind` dà `PermissionDenied`. Non serve su `127.0.0.1` e `::1`, dove possono collegarsi solo i programmi di questo computer. Accetta `0.0.0.0`, `::` o un indirizzo del computer. Con `::` riceve sia IPv4 sia IPv6, e gli indirizzi IPv4 restano tali.
- `UdpSocket` senza quel permesso, tranne che su `127.0.0.1` e `::1`, può usare solo la porta 0, scelta dal sistema, e riceve messaggi solo da indirizzi a cui ha scritto. `connect` rende noto anche l'indirizzo locale.
- `connect` rinuncia dopo 50 secondi. Se il computer non ha ancora un indirizzo l'errore è `NetworkUnreachable`.
- Un'attesa scaduta dà `TimedOut`.
- Un nome che non esiste, o che nessuno traduce, dà `NotFound`. `localhost` vale sempre `127.0.0.1`.
- `std` prende il canale al primo uso: dopo, `take_service("rete")` non trova nulla, e viceversa.

## Percorsi

- Ogni cartella concessa ha un percorso assoluto, per esempio `/dati`. Le cartelle intermedie e `/` si possono solo elencare.
- `..` toglie l'ultimo nome, senza consultare il disco.
- Un percorso fuori dalle cartelle concesse dà `PermissionDenied`. Il programma non può sapere se lì esiste qualcosa.
- `PATH` separa le cartelle con `:`.

## Funzioni disponibili

| Area | Situazione |
|---|---|
| Memoria, raccolte, testo, calcoli | Complete, con la virgola mobile e le istruzioni vettoriali SSE del processore |
| Thread, `Mutex`, `Condvar`, `RwLock`, canali, `thread_local!` | Completi, tranne i limiti qui sotto |
| File e cartelle | Lettura, scrittura, posizione, lunghezza, elenchi, creazione, eliminazione, spostamento, salvataggio su disco |
| Processi | Avvio, argomenti, variabili, flussi, attesa, arresto, codice di uscita |
| Rete | Connessioni TCP in uscita e in ingresso: attese massime, operazioni senza attesa, `peek`, `shutdown`, `nodelay`; messaggi UDP; nomi; IPv4 e IPv6 |
| Tempo | Orologio, attese e data, precisa al secondo |
| Panic | Il messaggio va tra gli errori del programma o, se mancano, nel registro del kernel; il programma termina |

## Funzioni mancanti

Dove è previsto un errore, il tipo è `Unsupported`.

| Funzione | Che cosa accade | Quando |
|---|---|---|
| Rete: multicast, indirizzi `fe80::` | Errore | Fase 10 |
| Rete: `linger`, `keepalive`, `ttl` | Errore | Da definire |
| Terminale | `is_terminal` risponde sempre no | Con il terminale |
| `available_parallelism` | Errore; molti programmi usano allora un solo thread | Da definire |
| Blocco dei file, collegamenti, date e permessi da modificare | Errore | Da definire |
| Permessi letti con `metadata` | Mai "sola lettura", anche se la cartella lo è | Da definire |
| Data di creazione e di ultimo accesso | Errore | Da definire |
| `current_exe` | Errore: il programma non sa da quale file proviene | Da definire |
| `process::id` | Panic: il sistema non offre un numero comune | Da definire |
| Un file come ingresso o uscita di un altro programma | Errore | Da definire |
| Numeri casuali | Dal processore o [dal kernel](../kernel/processi.md#numeri-casuali). Se nessuno dei due ne ha, panic; le tabelle hash usano invece valori prevedibili | Con un servizio di sistema |
| Continuare dopo un panic (`catch_unwind`), elenco delle chiamate | Assenti: un panic termina il programma | Da definire |
| Istruzioni vettoriali AVX-512 | `is_x86_feature_detected!` risponde di no; quelle fino ad AVX2 funzionano, se il processore le ha e sono [sicure](../decisions/0129-istruzioni-avx.md) | Da definire |
| Estensioni di altri sistemi (`std::os::unix`) | Assenti: un programma che le usa non si compila | Fase 14B, per i programmi Linux |

## Limiti

| Risorsa | Limite |
|---|---|
| Thread di un programma | 32; stack predefinito di 2 MiB, di cui contano 64 KiB subito e il resto quando si usa |
| Memoria di un programma avviato con `Command` | 8 MiB, sottratti a chi lo avvia |
| File di un programma | 8 MiB |
| Dati `thread_local!` diversi | 511 |

## Programmi di terze parti

| Programma | Situazione |
|---|---|
| [`hexyl`](../../third_party/README.md) 0.17.0 | Funziona; una modifica al codice |
| [`brush`](../apps/shell.md) 0.6.0 | Esegue script; [due modifiche](../../third_party/README.md) |

Per aggiungerne uno: compilarlo con lo scenario `std`, indicandolo in `PROGRAMS` (`tools/nova-dev/src/std_library.rs`), poi registrarne versione, licenze e modifiche. Gli ostacoli più comuni sono `libc` e `std::os::unix`.

## Prove

La rete si prova nello scenario `permessi`.

Scenario `std`: `userland/nova-std-test` usa soltanto `std`, si trova su un disco ext4 e viene avviato con due cartelle, una in sola lettura.

- File, cartelle, errori previsti e percorsi non concessi.
- Thread, sincronizzazione, dati propri eliminati alla fine.
- Programmi collegati tra loro, arrestati, interrotti da un panic, con uscite più grandi di un flusso.
- `hexyl` mostra un file scritto dal programma precedente e segnala un percorso non concesso.
- Al termine Linux controlla il filesystem, il file scritto e l'assenza di quelli vietati.
