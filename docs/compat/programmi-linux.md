# Programmi per Linux

NOVA OS può eseguire alcuni programmi scritti per Linux x86-64, senza modificarli e senza un kernel Linux. Il motivo delle scelte è nella decisione [0067](../decisions/0067-programmi-linux.md).

**Stato:** funzionano programmi statici da riga di comando con un solo thread, che usano file e avviano altri programmi. Thread, librerie dinamiche e rete seguono le tappe della decisione. Le scelte su file e processi sono nella decisione [0068](../decisions/0068-processi-dei-programmi-linux.md).

## Come funziona

| Parte | Compito |
|---|---|
| Kernel | Non conosce Linux. Offre memoria a indirizzi scelti e rimanda le istruzioni `syscall` a una funzione dello stesso processo, vedere [Processi](../kernel/processi.md#programmi-di-altri-sistemi) |
| `compat/nova-linux-runtime` | Carica il programma, ne prepara lo stack e ne traduce le chiamate |
| `compat/nova-linux-abi` | Formato dei programmi, stack iniziale, regole della memoria, numeri e nomi delle chiamate. Si prova su Linux |
| `compat/nova-linux-test` | Programma Rust ordinario per Linux, usato nelle prove |

Chi avvia un programma Linux esegue `nova-linux-runtime` con [`Launch::can_place`](../../userland/nova-rt/src/process.rs). Il primo argomento è il percorso di `nova-linux-runtime`, il secondo quello del programma; seguono gli argomenti del programma, compreso il primo, che di solito ne ripete il nome. Se questo non si può eseguire l'esito è 126, se non si trova 127, e il motivo compare tra gli errori. Un programma finito per un segnale ha come esito 256 più il numero del segnale.

## Isolamento

Il traduttore e il programma stanno nello stesso processo. Il programma può quindi danneggiare il traduttore, ma non ottiene nulla: il processo possiede soltanto le cartelle e i flussi ricevuti da chi lo ha avviato, e il kernel lo controlla come ogni altro.

Il traduttore verifica comunque ogni indirizzo ricevuto: uno sbagliato diventa l'errore `EFAULT`, come su Linux. Programma, memoria e stack partono da indirizzi casuali, se il programma lo permette. Senza numeri casuali del processore il programma non parte, perché ne dipendono le sue difese.

## Chiamate

| Gruppo | Chiamate | Limiti |
|---|---|---|
| File aperti | `open`, `openat`, `creat`, `close`, `read`, `readv`, `pread64`, `write`, `writev`, `pwrite64`, `lseek`, `truncate`, `ftruncate`, `fsync`, `fdatasync`, `sync`, `dup`, `dup2`, `dup3`, `pipe`, `pipe2`, `poll`, `fcntl`, `ioctl` | 64 file aperti insieme per cartella concessa. Nessun terminale e nessun blocco dei file |
| Cartelle | `stat`, `lstat`, `fstat`, `newfstatat`, `statx`, `access`, `faccessat`, `faccessat2`, `getdents64`, `getcwd`, `chdir`, `fchdir`, `mkdir`, `mkdirat`, `rmdir`, `unlink`, `unlinkat`, `rename`, `renameat`, `renameat2`, `readlink`, `readlinkat` | Nessun collegamento, simbolico o no |
| Permessi e date | `chmod`, `fchmod`, `fchmodat`, `umask`, `utimensat` | Accettate senza effetto |
| Memoria | `mmap`, `munmap`, `mprotect`, `mremap`, `madvise`, `brk` | Di un file si ottiene una copia: le modifiche condivise danno `ENODEV`. Mai scrivibile ed eseguibile insieme: l'errore è `EACCES` |
| Tempo | `clock_gettime`, `clock_getres`, `gettimeofday`, `time`, `nanosleep`, `clock_nanosleep` | Data, tempo dall'avvio |
| Processo | `exit`, `exit_group`, `getpid`, `gettid`, `getppid`, `getuid`, `getgid`, `geteuid`, `getegid`, `arch_prctl`, `prctl`, `set_tid_address`, `set_robust_list`, `sched_yield`, `sched_getaffinity`, `uname`, `getrlimit`, `prlimit64`, `getrandom` | Numeri fittizi per processo e utente |
| Altri programmi | `vfork`, `clone` con lo stesso effetto, `execve`, `wait4`, `setsid`, `setpgid`, `getpgid`, `getpgrp` | Non `fork`. Gli script indicano nella prima riga il programma che li legge |
| Segnali | `rt_sigaction`, `rt_sigprocmask`, `sigaltstack`, `kill`, `tkill`, `tgkill` | Il programma può terminare o ignorare i propri e fermare i programmi che ha avviato. Non può ancora riceverli in una funzione |

Ogni altra chiamata restituisce `ENOSYS` e compare una volta nel registro, con nome e numero.

Differenze da ricordare:

- la memoria chiesta è occupata subito, non al primo uso; quella senza permessi non ne occupa;
- lo stack è di 1 MiB e non cresce;
- un accesso vietato termina il processo senza passare dal programma.

## File

Il programma vede solo le cartelle ricevute, nei percorsi scelti da chi lo avvia; la radice elenca queste e nient'altro. Esistono in più `/dev/null`, `/dev/zero`, `/dev/random`, `/dev/urandom` e `/proc/self/exe`. Ogni file sembra leggibile, modificabile ed eseguibile: decide poi il servizio dei file.

## Prove

- `cargo test --package nova-linux-abi`: programmi malformati, stack, regole della memoria confrontate pagina per pagina con un modello, nomi delle chiamate;
- `cargo nova run --scenario linux`: lo stesso programma, compilato per Linux con indirizzi variabili e fissi, usa libreria standard, memoria, tempo, file, altri programmi e richieste errate; poi codici di uscita, accessi vietati, stack esaurito, file inadatti e avvio senza autorizzazione.
