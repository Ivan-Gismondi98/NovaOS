# Programmi per Linux

NOVA OS può eseguire alcuni programmi scritti per Linux x86-64, senza modificarli e senza un kernel Linux. Il motivo delle scelte è nella decisione [0067](../decisions/0067-programmi-linux.md).

**Stato:** funzionano programmi statici da riga di comando con un solo thread. File, processi, thread, librerie dinamiche e rete seguono le tappe della decisione.

## Come funziona

| Parte | Compito |
|---|---|
| Kernel | Non conosce Linux. Offre memoria a indirizzi scelti e rimanda le istruzioni `syscall` a una funzione dello stesso processo, vedere [Processi](../kernel/processi.md#programmi-di-altri-sistemi) |
| `compat/nova-linux-runtime` | Carica il programma, ne prepara lo stack e ne traduce le chiamate |
| `compat/nova-linux-abi` | Formato dei programmi, stack iniziale, regole della memoria, numeri e nomi delle chiamate. Si prova su Linux |
| `compat/nova-linux-test` | Programma Rust ordinario per Linux, usato nelle prove |

Chi avvia un programma Linux esegue `nova-linux-runtime` con [`Launch::can_place`](../../userland/nova-rt/src/process.rs). Il primo argomento è il nome, il secondo il percorso del programma; gli altri passano al programma. Se questo non si può eseguire l'esito è 126, se non si trova 127, e il motivo compare tra gli errori.

## Isolamento

Il traduttore e il programma stanno nello stesso processo. Il programma può quindi danneggiare il traduttore, ma non ottiene nulla: il processo possiede soltanto le cartelle e i flussi ricevuti da chi lo ha avviato, e il kernel lo controlla come ogni altro.

Il traduttore verifica comunque ogni indirizzo ricevuto: uno sbagliato diventa l'errore `EFAULT`, come su Linux. Programma, memoria e stack partono da indirizzi casuali, se il programma lo permette. Senza numeri casuali del processore il programma non parte, perché ne dipendono le sue difese.

## Chiamate

| Gruppo | Chiamate | Limiti |
|---|---|---|
| Flussi | `read`, `readv`, `write`, `writev`, `close`, `fstat`, `poll`, `fcntl`, `ioctl` | Solo i descrittori 0, 1 e 2. `poll` li indica sempre pronti |
| Memoria | `mmap`, `munmap`, `mprotect`, `mremap`, `madvise`, `brk` | Senza file. Mai scrivibile ed eseguibile insieme: l'errore è `EACCES` |
| Tempo | `clock_gettime`, `clock_getres`, `gettimeofday`, `time`, `nanosleep`, `clock_nanosleep` | Data, tempo dall'avvio |
| Processo | `exit`, `exit_group`, `getpid`, `gettid`, `getppid`, `getuid`, `getgid`, `geteuid`, `getegid`, `arch_prctl`, `prctl`, `set_tid_address`, `set_robust_list`, `sched_yield`, `sched_getaffinity`, `uname`, `getrlimit`, `prlimit64`, `getrandom` | Numeri fittizi per processo e utente |
| Segnali | `rt_sigaction`, `rt_sigprocmask`, `sigaltstack`, `kill`, `tkill`, `tgkill` | Il programma può terminare o ignorare i propri. Non può ancora riceverli in una funzione |

Ogni altra chiamata restituisce `ENOSYS` e compare una volta nel registro, con nome e numero.

Differenze da ricordare:

- la memoria chiesta è occupata subito, non al primo uso; quella senza permessi non ne occupa;
- lo stack è di 1 MiB e non cresce;
- un accesso vietato termina il processo senza passare dal programma.

## Prove

- `cargo test --package nova-linux-abi`: programmi malformati, stack, regole della memoria confrontate pagina per pagina con un modello, nomi delle chiamate;
- `cargo nova run --scenario linux`: lo stesso programma, compilato per Linux con indirizzi variabili e fissi, usa libreria standard, memoria, tempo e richieste errate; poi codici di uscita, accessi vietati, stack esaurito, file inadatti e avvio senza autorizzazione.
