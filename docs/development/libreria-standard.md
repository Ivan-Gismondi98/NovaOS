# Libreria standard di Rust

Un programma Rust ordinario, che usa solo `std`, può leggere e scrivere file, creare thread e avviare altri programmi su NOVA OS. Le scelte e i motivi sono nella [decisione 0022](../decisions/0022-libreria-standard.md).

```text
programma ── std ── nova-program ── nova-rt ── kernel e servizio dei file
```

| Parte | Compito |
|---|---|
| `third_party/rust-std` | Modifiche alla libreria di Rust |
| `userland/nova-program` | Dati di avvio e accesso ai file, utili anche a chi avvia programmi |
| `userland/nova-rt` | Chiamate al kernel |
| `userland/x86_64-unknown-nova.json` | Descrizione del sistema per il compilatore |

La versione è quella di `rust-toolchain.toml`. `cargo nova run --scenario std` compila la libreria la prima volta e a ogni modifica, circa mezzo minuto, poi i programmi.

## Che cosa riceve un programma

Chi lo avvia gli consegna un canale con argomenti, variabili, cartelle, cartella corrente e flussi di ingresso, uscita ed errori. **Il programma ha soltanto questo.** Senza cartelle non raggiunge alcun file; con una cartella in sola lettura non la può modificare.

I programmi che avvia a sua volta ricevono le stesse cartelle, con gli stessi diritti, oppure meno, mai di più. I servizi non vengono trasmessi.

## Servizi

`std::os::nova::take_service(nome)` consegna, una volta sola, il canale verso un servizio che il programma ha ricevuto.

`std::os::nova::CommandExt` avvia un programma con meno diritti: `folder` indica le sole cartelle da concedere, `no_folders` nessuna, `service` un canale da consegnare, `max_threads` il numero massimo di thread, compresi quelli dei programmi che avvierà. Lo usa l'avvio delle [applicazioni](../services/permessi.md).

Queste aggiunte alle funzioni di `std` sono provvisorie. I programmi ordinari non ne hanno bisogno.

## Percorsi

- Ogni cartella concessa ha un percorso assoluto, per esempio `/dati`. Le cartelle intermedie e `/` si possono solo elencare.
- `..` toglie l'ultimo nome, senza consultare il disco.
- Un percorso fuori dalle cartelle concesse dà `PermissionDenied`. Il programma non può sapere se lì esiste qualcosa.
- `PATH` separa le cartelle con `:`.

## Funzioni disponibili

| Area | Situazione |
|---|---|
| Memoria, raccolte, testo, calcoli | Complete. La virgola mobile è calcolata dal compilatore, quindi lenta |
| Thread, `Mutex`, `Condvar`, `RwLock`, canali, `thread_local!` | Completi, tranne i limiti qui sotto |
| File e cartelle | Lettura, scrittura, posizione, lunghezza, elenchi, creazione, eliminazione, spostamento, salvataggio su disco |
| Processi | Avvio, argomenti, variabili, flussi, attesa, arresto, codice di uscita |
| Tempo | Orologio, attese e data, precisa al secondo |
| Panic | Il messaggio va tra gli errori del programma o, se mancano, nel registro del kernel; il programma termina |

## Funzioni mancanti

Dove è previsto un errore, il tipo è `Unsupported`.

| Funzione | Che cosa accade | Quando |
|---|---|---|
| Rete (`std::net`) | Errore | Fase 10 |
| Terminale | `is_terminal` risponde sempre no | Con il terminale |
| `available_parallelism` | Errore; molti programmi usano allora un solo thread | Da definire |
| Blocco dei file, collegamenti, date e permessi da modificare | Errore | Da definire |
| Permessi letti con `metadata` | Mai "sola lettura", anche se la cartella lo è | Da definire |
| Data di creazione e di ultimo accesso | Errore | Da definire |
| `current_exe` | Errore: il programma non sa da quale file proviene | Da definire |
| `process::id` | Panic: il sistema non offre un numero comune | Da definire |
| Un file come ingresso o uscita di un altro programma | Errore | Da definire |
| Numeri casuali | Dal processore. Se non li offre, panic; le tabelle hash usano invece valori prevedibili | Con un servizio di sistema |
| Continuare dopo un panic (`catch_unwind`), elenco delle chiamate | Assenti: un panic termina il programma | Da definire |
| Istruzioni vettoriali | Non usate né dichiarate disponibili | Con i registri vettoriali |
| Estensioni di altri sistemi (`std::os::unix`) | Assenti: un programma che le usa non si compila | Fase 14B, per i programmi Linux |

## Limiti

| Risorsa | Limite |
|---|---|
| Thread di un programma | 32; stack predefinito di 256 KiB, che conta subito tra le pagine |
| Memoria di un programma avviato con `Command` | 8 MiB, sottratti a chi lo avvia |
| File di un programma | 8 MiB |
| Dati `thread_local!` diversi | 511 |

## Programmi di terze parti

| Programma | Situazione |
|---|---|
| [`hexyl`](../../third_party/README.md) 0.17.0 | Funziona; una modifica al codice |

Per aggiungerne uno: compilarlo con lo scenario `std`, indicandolo in `PROGRAMS` (`tools/nova-dev/src/std_library.rs`), poi registrarne versione, licenze e modifiche. Gli ostacoli più comuni sono `libc` e `std::os::unix`.

## Prove

Scenario `std`: `userland/nova-std-test` usa soltanto `std`, si trova su un disco ext4 e viene avviato con due cartelle, una in sola lettura.

- File, cartelle, errori previsti e percorsi non concessi.
- Thread, sincronizzazione, dati propri eliminati alla fine.
- Programmi collegati tra loro, arrestati, interrotti da un panic, con uscite più grandi di un flusso.
- `hexyl` mostra un file scritto dal programma precedente e segnala un percorso non concesso.
- Al termine Linux controlla il filesystem, il file scritto e l'assenza di quelli vietati.
