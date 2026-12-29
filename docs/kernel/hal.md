# HAL e gestione delle eccezioni

`kernel/nova-hal` contiene il codice che dipende dal processore. `kernel/nova-kernel` usa solo i nomi esportati dal crate, uguali per ogni architettura. x86-64 è completa. ARM64 arriva al primo thread, senza programmi né driver: vedere [Kernel su ARM64](arm64.md). Il resto di questa pagina descrive x86-64.

## Che cosa offre

| Funzione | Effetto |
|---|---|
| `init` | Sostituisce segmenti e tabella delle eccezioni del loader con quelli del kernel |
| `SerialPort` | Scrive su COM1, 115200 baud, senza interrupt |
| `AddressSpace`, `enable_protections` | Tabelle di pagina e protezioni: vedere [Memoria del kernel](memoria.md) |
| `Lock` | Accesso esclusivo ai dati condivisi, con interrupt disabilitati |
| `init_interrupts`, `set_timer`, `ReferenceCounter` | Interrupt e timer: vedere [Interrupt e tempo](interrupt-e-tempo.md) |
| `init_processor`, `flush_all_processors` | Altri processori: vedere [Processori](processori.md) |
| `Context`, `switch_context` | Cambio di contesto: vedere [Thread](thread.md) |
| `run_user`, `leave_user`, `set_user_handlers` | Codice utente e chiamate: vedere [Processi](processi.md) |
| `MISSING`, `ARCHITECTURE` | Parti che mancano a un'architettura, e il suo nome |
| `cpu_info` | Legge produttore e modello del processore |
| `halt` | Ferma il processore |
| `provoke`, `exit_emulator` | Servono solo alle prove in QEMU |

## Messaggi sullo schermo

Il kernel scrive i messaggi sulla porta seriale e ne conserva gli ultimi 16 KiB in memoria. Se il firmware ha lasciato uno schermo, li mostra anche lì:

- quando si ferma, con il motivo in evidenza;
- dopo 60 secondi, se nessun programma ha ancora usato lo schermo;
- dall'inizio, con il [parametro](../boot/protocollo-di-avvio.md#parametri-riconosciuti) `messaggi=schermo`.

Durante un blocco non attende altri processori e non alloca memoria. I caratteri e la loro disposizione stanno in `kernel/nova-boot-screen`, che si prova anche su Linux. I motivi delle scelte sono nella decisione [0276](../decisions/0276-messaggi-del-kernel-sullo-schermo.md).

## Eccezioni

Il kernel gestisce le 32 eccezioni definite dal processore. Ogni ingresso salva i registri e chiama la funzione indicata a `init`:

- dopo un punto di interruzione il kernel scrive un messaggio e riprende;
- un errore di un programma termina soltanto il suo processo;
- ogni altra eccezione diventa un panic, con motivo, registri e posizione dell'istruzione.

Doppio errore, interrupt non mascherabile ed errore hardware usano ciascuno uno stack separato da 16 KiB. Sotto lo stack principale, da 64 KiB, c'è una pagina non mappata: se lo stack si esaurisce, il processore segnala un doppio errore invece di sovrascrivere altri dati.

Il kernel cambia posizione a ogni avvio. Per questo il messaggio indica anche l'indirizzo nel file, da cui si risale alla riga di codice:

```sh
addr2line -fCe target/x86_64-unknown-none/debug/nova-kernel <indirizzo>
```

Il codice di ingresso applica anche le [difese dall'esecuzione speculativa](esecuzione-speculativa.md): chi lo modifica deve seguirne le regole.

## Regole per il codice `unsafe`

- È ammesso in `nova-hal`, in `nova-speculation`, nel punto di ingresso (`entry.rs`), nella lettura dei dati del loader (`main.rs`, `limine.rs`) e nella lettura tramite la mappa diretta (`boot_data.rs`), nella gestione della memoria (`memory.rs`, `heap.rs`), nell'avvio dei processori (`processors.rs`), nei thread, nei processi e nelle attese (`threads.rs`, `process.rs`, `sync.rs`), nell'avvio dell'orologio (`time.rs`) e nelle prove (`tests.rs`).
- Ogni blocco spiega perché è corretto; clippy rifiuta quelli senza spiegazione.
- Le funzioni chiamate dall'assembly usano la convenzione System V e strutture `repr(C)`.
- Il kernel non usa registri in virgola mobile o SIMD: il target `x86_64-unknown-none` li esclude. Contengono sempre i valori dell'ultimo programma eseguito, che il kernel salva solo quando passa a un altro.

## Limiti attuali

- Gli stack separati non hanno una pagina di protezione propria.
- Provato solo in QEMU con emulazione software.
