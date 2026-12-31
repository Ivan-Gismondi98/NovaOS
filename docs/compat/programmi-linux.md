# Programmi per Linux

NOVA OS può eseguire alcuni programmi scritti per Linux, per lo stesso tipo di processore del computer, x86-64 o [ARM64](#processori-arm64), senza modificarli e senza un kernel Linux. Il motivo delle scelte è nella decisione [0067](../decisions/0067-programmi-linux.md).

**Stato:** funzionano programmi statici da riga di comando anche con più thread e librerie dinamiche, che usano file e avviano altri programmi. Una shell può eseguire script o ricevere comandi da un [terminale](terminale.md), e con il permesso i programmi usano la rete. Le scelte su file e processi sono nella decisione [0068](../decisions/0068-processi-dei-programmi-linux.md), quelle sui thread nella [0069](../decisions/0069-thread-dei-programmi-linux.md), quelle su librerie e memoria nella [0070](../decisions/0070-librerie-e-memoria-dei-programmi-linux.md), quelle su `fork` nella [0071](../decisions/0071-copia-dei-processi-linux.md), quelle sui segnali nella [0072](../decisions/0072-segnali-dei-programmi-linux.md), quelle sulla rete nella [0073](../decisions/0073-rete-dei-programmi-linux.md), quelle sui pacchetti nella [0074](../decisions/0074-applicazioni-linux.md), quelle su terminale e interruzioni nelle [0161](../decisions/0161-terminale.md) e [0162](../decisions/0162-interruzione-dei-programmi.md). Un programma può aprire [finestre](#finestre), decisione [0231](../decisions/0231-finestre-dei-programmi-linux.md). Si può installare come [applicazione](../apps/pacchetti.md#applicazioni-per-linux). Ecco [quelli provati](programmi-provati.md).

## Come funziona

| Parte | Compito |
|---|---|
| Kernel | Non conosce Linux. Offre memoria a indirizzi scelti e rimanda le istruzioni `syscall`, o `svc #0` su ARM64, a una funzione dello stesso processo, vedere [Processi](../kernel/processi.md#programmi-di-altri-sistemi) |
| `compat/nova-linux-runtime` | Carica il programma, ne prepara lo stack e ne traduce le chiamate |
| `compat/nova-linux-wayland` | La parte del servizio grafico nel protocollo Wayland. Non chiama il sistema: si prova su Linux, anche con programmi veri |
| `compat/nova-linux-bus` | Il portale a cui i programmi chiedono la finestra per i file, nel protocollo di D-Bus. Si prova su Linux |
| `compat/nova-linux-pulse` | La parte del servizio audio nel protocollo di PulseAudio. Anche questo si prova su Linux |
| `compat/nova-linux-abi` | Formato dei programmi, stack iniziale, regole della memoria, numeri e nomi delle chiamate. Si prova su Linux |
| `compat/nova-linux-test` | Programma Rust ordinario per Linux, usato nelle prove |

Chi avvia un programma Linux esegue `nova-linux-runtime` con [`Launch::can_place`](../../userland/nova-rt/src/process.rs). Il primo argomento è il percorso di `nova-linux-runtime`, il secondo quello del programma; seguono gli argomenti del programma, compreso il primo, che di solito ne ripete il nome. Se questo non si può eseguire l'esito è 126, se non si trova 127, e il motivo compare tra gli errori. Un programma finito per un segnale ha come esito 256 più il numero del segnale.

Ogni thread del programma è un thread di NOVA OS. Il traduttore esegue una chiamata alla volta, ma non fa attendere gli altri mentre un thread aspetta il disco, dati, tempo, un blocco o la fine di un programma: lascia il proprio stato libero e poi ripete la chiamata da capo, con tutti i controlli. Per il disco ricorda le risposte già avute e il file con cui ha cominciato, e la posizione del file resta sua fino alla fine. Così nessuna modifica avviene due volte o nel file sbagliato: vedere la [decisione 0361](../decisions/0361-attese-del-disco-nei-programmi-linux.md). Fanno eccezione `mmap` di un file, `execve` e `fork`, che attendono il disco trattenendo gli altri thread.

## Isolamento

Il traduttore e il programma stanno nello stesso processo. Il programma può quindi danneggiare il traduttore, ma non ottiene nulla: il processo possiede soltanto le cartelle e i flussi ricevuti da chi lo ha avviato, e il kernel lo controlla come ogni altro.

Il traduttore verifica comunque ogni indirizzo ricevuto: uno sbagliato diventa l'errore `EFAULT`, come su Linux. Programma, memoria e stack partono da indirizzi casuali, se il programma lo permette. Senza numeri casuali del processore il programma non parte, perché ne dipendono le sue difese.

## Chiamate

| Gruppo | Chiamate | Limiti |
|---|---|---|
| File aperti | `open`, `openat`, `creat`, `close`, `close_range`, `read`, `readv`, `pread64`, `preadv`, `preadv2`, `write`, `writev`, `pwrite64`, `pwritev`, `pwritev2`, `lseek`, `truncate`, `ftruncate`, `fallocate`, `fsync`, `fdatasync`, `sync`, `dup`, `dup2`, `dup3`, `pipe`, `pipe2`, `poll`, `ppoll`, `select`, `pselect6`, `fcntl`, `flock`, `ioctl` | 1024 file aperti insieme. [Blocchi](../decisions/0233-blocchi-sui-file.md) con `fcntl` e `flock`: un'attesa circolare non si riconosce, e `flock` su un file ricevuto da un altro programma dà `ENOLCK`. Un elenco di parti si trasferisce per intero solo con i file; altrove passa la prima, e il programma ripete la chiamata. `fallocate` vale solo per la memoria senza nome, altrimenti dà `EOPNOTSUPP`: le librerie C occupano lo spazio scrivendo. `ioctl` vale solo per le prese, il [terminale](terminale.md) e il [suono](#suono) |
| Attese su molti file | `epoll_create`, `epoll_create1`, `epoll_ctl`, `epoll_wait`, `epoll_pwait`, `epoll_pwait2`, `eventfd`, `eventfd2`, `timerfd_create`, `timerfd_settime`, `timerfd_gettime`, `inotify_init`, `inotify_init1`, `inotify_add_watch`, `inotify_rm_watch` | Con `EPOLLET` un evento già comunicato può ripetersi. Ogni scrittura in un `eventfd` è una novità, anche senza letture. Per `inotify` vedere [File osservati](#file-osservati) |
| Prese | `socket`, `socketpair`, `connect`, `bind`, `listen`, `accept`, `accept4`, `sendto`, `sendmsg`, `sendmmsg`, `recvfrom`, `recvmsg`, `shutdown`, `getsockname`, `getpeername`, `setsockopt`, `getsockopt` | TCP e UDP, vedere [Rete](#rete). Tra programmi dello stesso computer solo flussi, coppie già collegate e prese con un nome della stessa applicazione, vedere [Programmi che collaborano](#programmi-che-collaborano), e la presa delle [finestre](#finestre) |
| Cartelle | `stat`, `lstat`, `fstat`, `newfstatat`, `statx`, `access`, `faccessat`, `faccessat2`, `getdents64`, `getcwd`, `chdir`, `fchdir`, `mkdir`, `mkdirat`, `rmdir`, `unlink`, `unlinkat`, `rename`, `renameat`, `renameat2`, `readlink`, `readlinkat`, `link`, `linkat`, `symlink`, `symlinkat`, `statfs`, `fstatfs` | I dischi non hanno collegamenti: crearne uno dà `EPERM`. Fa eccezione un collegamento simbolico verso ciò che non esiste, che molti programmi usano come appunto: dura quanto il programma. `statfs` indica lo spazio del disco |
| Permessi e date | `chmod`, `fchmod`, `fchmodat`, `umask`, `utimensat`, `fadvise64` | Accettate senza effetto |
| Attributi dei file | `listxattr`, `getxattr`, `setxattr`, `removexattr` e le varianti con `l` e `f` | L'elenco è sempre vuoto, il resto dà `EOPNOTSUPP`, come su un disco che non li conosce |
| Memoria | `mmap`, `munmap`, `mprotect`, `mremap`, `madvise`, `mincore`, `brk`, `memfd_create` | Di un file di una cartella si ottiene una copia: le modifiche condivise danno `ENODEV`, e anche la lettura condivisa di un file aperto in scrittura, che non si aggiornerebbe. La memoria di `memfd_create`, e quella condivisa senza file, è la stessa in tutti i processi che la ricevono. Mai scrivibile ed eseguibile insieme: l'errore è `EACCES` |
| Tempo | `clock_gettime`, `clock_getres`, `gettimeofday`, `time`, `nanosleep`, `clock_nanosleep` | Data, tempo dall'avvio. Vedere [Ora](#ora) |
| Processo | `exit`, `exit_group`, `getpid`, `gettid`, `getppid`, `getuid`, `getgid`, `geteuid`, `getegid`, `getresuid`, `getresgid`, `arch_prctl`, `prctl`, `unshare`, `chroot`, `capget`, `capset`, `seccomp`, `set_tid_address`, `set_robust_list`, `getpriority`, `setpriority`, `sched_yield`, `sched_getaffinity`, `sysinfo`, `getrusage`, `uname`, `getrlimit`, `setrlimit`, `prlimit64`, `getrandom` | Numeri fittizi per processo e utente. La priorità è sempre quella normale. La memoria del computer è quella che il programma può usare, o 128 MiB liberi se non ha un limite. Un limite si può abbassare e rileggere, ma valgono quelli che NOVA OS dà all'applicazione. `getrusage` non distingue il tempo del sistema e risponde zero per il solo thread e per i programmi avviati |
| Altri programmi | `fork`, `vfork`, `clone` con gli stessi effetti, `execve`, `wait4`, `waitid`, `setsid`, `getsid`, `setpgid`, `getpgid`, `getpgrp` | Gli script indicano nella prima riga il programma che li legge. `clone3` e `pidfd_open` danno `ENOSYS`: le librerie C usano le chiamate precedenti |
| Thread | `clone` con memoria, file e segnali in comune, `futex` per attese, risvegli, anche con una modifica, spostamenti e gruppi | Nessun blocco con priorità ereditata. `execve` riesce solo con un thread, o dopo `vfork` |
| Segnali | `rt_sigaction`, `rt_sigprocmask`, `rt_sigpending`, `rt_sigsuspend`, `rt_sigtimedwait`, `rt_sigreturn`, `sigaltstack`, `kill`, `tkill`, `tgkill`, `pause`, `alarm`, `getitimer`, `setitimer` | Vedere [Segnali](#segnali) |

Ogni altra chiamata restituisce `ENOSYS` e compare una volta nel registro, con nome e numero.

Differenze da ricordare:

- una sola richiesta di memoria non può superare quella concessa al programma; finita quella, il primo uso di una nuova pagina lo termina;
- i file messi in memoria si copiano per intero, anche se poi se ne usa poco;
- lo stack è di 1 MiB e non cresce;
- un accesso vietato termina sempre il programma.

## Ora

Un programma può chiedere l'ora migliaia di volte al secondo. Come Linux, il traduttore gli dà una piccola libreria, il vDSO, che la libreria C trova da sola: contiene `clock_gettime`, `gettimeofday` e `time`, e chiede l'ora al kernel senza passare dalla traduzione e senza attendere gli altri thread. La costruisce [`clock.rs`](../../compat/nova-linux-abi/src/clock.rs). Un programma che non la usa ottiene le stesse risposte dalle chiamate ordinarie.

La libreria occupa due pagine: una di codice e una, che il programma può solo leggere, con gli indirizzi delle funzioni vere. Un processo creato con `fork` riceve la copia e vi scrive i propri.

## Segnali

Un programma può ricevere i segnali in una propria funzione, ignorarli, bloccarli o attenderli. Raggiungono un solo thread o tutto il processo, e interrompono le attese come su Linux; con `SA_RESTART` la chiamata ricomincia.

Li può inviare a sé stesso, ai programmi che ha avviato e a quello che ha avviato lui. Il kernel non li conosce: i due processi hanno in comune una pagina con un contatore per segnale, e un evento per avvisarsi. Un segnale che termina il programma ha effetto subito. `SIGSTOP` e Ctrl+Z lo sospendono, `SIGCONT` lo riprende.

Limiti:

- mentre il programma calcola senza chiamare il sistema, la funzione inizia dopo qualche millisecondo; la fine di un programma avviato si scopre solo alla chiamata successiva;
- un accesso vietato o un altro errore del processore termina il programma, anche se una funzione dovrebbe riceverlo;
- più segnali uguali in attesa contano come uno, anche per i numeri da 32 a 64;
- senza un terminale, `kill` con un gruppo raggiunge solo il processo e quelli che ha avviato.

## Programmi che collaborano

I processi di una stessa applicazione possono dividersi il lavoro, come fanno RSCode e VSCodium. Le scelte e i limiti sono nella decisione [0323](../decisions/0323-programmi-che-collaborano.md).

- `socketpair` crea flussi, messaggi e pacchetti, che conservano i propri confini. Un messaggio può portare file aperti con `SCM_RIGHTS`: memoria, flussi, altre coppie di prese e file delle cartelle.
- Una presa con un nome, creata con `bind`, si raggiunge dal processo che l'ha offerta e da quelli che ha avviato dopo.
- `SO_PEERCRED` e `SO_PASSCRED` dicono quale processo invia.
- Un `futex` in memoria condivisa vale tra processi diversi.
- Nessuno può raggiungere un processo di un'altra applicazione: servono file aperti ricevuti da chi li ha già.
- Il traduttore da avviare in ogni nuovo processo passa da un processo all'altro. Il kernel ne tiene una copia per applicazione: una per processo finirebbe lo [spazio per i programmi](../kernel/messaggi.md).
- Programma, librerie e altri file grandi del pacchetto stanno in memoria una volta sola, anche se li usano più processi: vedere la decisione [0327](../decisions/0327-codice-in-comune-tra-i-processi.md).

## Processi senza permessi

Un browser legge le pagine in processi che, dopo l'avvio, rinunciano a tutto. NOVA OS traduce i passi di Linux nel [recinto del kernel](../kernel/processi.md#rinuncia-ai-permessi). Le scelte sono nella decisione [0337](../decisions/0337-recinto-dei-programmi-linux.md).

| Passo su Linux | Effetto in NOVA OS |
|---|---|
| `clone` o `unshare` con utenti, processi e rete propri | Numeri propri, niente terminale né segnali verso l'esterno, niente canale verso la rete |
| `chroot` verso `/proc/self/fdinfo/` | Il processo perde i canali verso cartelle, finestre, audio e terminale. Ogni altra destinazione dà `EPERM` |
| `capset` | I privilegi si tolgono e non tornano |
| `seccomp`, o `prctl` con `PR_SET_SECCOMP` | Il filtro si applica a ogni chiamata. Un processo già senza cartelle e senza rete entra anche nel recinto del kernel, e non ne esce più |

Un processo che ha un filtro ma vede ancora le cartelle resta fuori dal recinto: la sua protezione è solo il filtro, che un programma compromesso può scavalcare. Un file inviato a un processo senza cartelle arriva con il suo contenuto, in sola lettura.

## Copia di un processo

`fork` crea un processo di NOVA OS con lo stesso traduttore. Il kernel gli consegna una copia della memoria a indirizzi scelti, comprese le pagine solo prenotate; il traduttore invia il resto: registri, file aperti, azioni dei segnali e descrizione della memoria. Prosegue solo il thread che lo ha chiesto, come su Linux. I due processi hanno in comune solo i flussi, le coppie di prese e la memoria condivisa.

La memoria resta in comune finché uno dei due non la modifica, una pagina alla volta: vedere la decisione [0128](../decisions/0128-memoria-al-primo-uso.md). Un programma e quelli che avvia si dividono la stessa quantità di memoria. Quando basta avviare un programma, `vfork` costa meno, e le librerie C lo preferiscono.

## Librerie dinamiche

Un programma collegato in modo dinamico indica un altro programma, di solito `/lib64/ld-linux-x86-64.so.2`, che ne carica le librerie. Il traduttore li mette in memoria entrambi e fa partire il secondo, come Linux. NOVA OS non fornisce queste librerie: chi avvia il programma gli concede le cartelle in cui le cerca, per Ubuntu `/lib64` e `/lib/x86_64-linux-gnu`, su ARM64 `/lib` e `/lib/aarch64-linux-gnu`. Funzionano `glibc` e `musl`.

## Processori ARM64

Il traduttore è lo stesso. Le parti che dipendono dal processore sono in `src/calls/x86_64.rs` e `src/calls/aarch64.rs`, i numeri delle chiamate e il formato dei programmi in [`machine.rs`](../../compat/nova-linux-abi/src/machine.rs). Le scelte sono nella decisione [0345](../decisions/0345-programmi-linux-su-arm64.md).

| Aspetto | Su ARM64 |
|---|---|
| Chiamate | Quelle della tabella che Linux offre su ARM64: mancano le più vecchie, come `open`, `fork` e `pipe`. Il registro indica sempre il nome |
| Funzioni che ricevono un segnale | Trovano e possono cambiare tutti i registri, anche vettoriali |
| Capacità dichiarate del processore | Solo virgola mobile e registri vettoriali di base: le librerie scelgono versioni più lente ma sicure |
| Provati | Il programma di prova, `dash`, `bash`, `less`, `nano` e i comandi di base di Ubuntu 24.04 usati nelle prove |

Finestre e suono usano lo stesso codice di x86-64, ma su ARM64 non sono stati provati. Valgono i [limiti di ARM64](../kernel/arm64.md#limiti-attuali).

## File osservati

`inotify` avvisa un programma quando cambia un file o il contenuto di una cartella. Il servizio dei file di NOVA OS non invia questi avvisi, quindi il traduttore confronta ogni tanto ciò che c'è con ciò che c'era: vedere la decisione [0326](../decisions/0326-file-osservati-sveglie-e-prese.md). Un cambiamento si scopre dopo circa un secondo; chi osserva migliaia di file aspetta di più.

Letture, aperture e cambi di permessi non si segnalano. Di due cambiamenti vicini si può vedere solo il risultato.

## Rete

Un programma usa la rete solo se chi lo avvia gli consegna un canale verso il [servizio di rete](../network/servizio-di-rete.md); senza, `socket` dà `EACCES`. Valgono le regole di ogni altro programma: permessi, numero di connessioni, limiti sulla rete locale e sulle connessioni in ingresso. I programmi che avvia ricevono un canale proprio, con gli stessi diritti.

**Nomi.** Le librerie C traducono i nomi da sé, inviando domande a un traduttore. Se nessun file di configurazione ne indica uno, `glibc` e `musl` le inviano a questo computer, alla porta 53. Il traduttore delle chiamate le riconosce e chiede gli indirizzi al servizio di rete, quindi un programma non ha bisogno di raggiungere il router per conoscerli. Un programma non può perciò offrire un proprio traduttore a quella porta.

Limiti:

- ogni processo usa un canale per ogni cartella concessa, e il servizio dei file ne serve 511 in tutto: con una cinquantina di processi insieme `fork` può rispondere `EMFILE`;
- una presa con un nome vale solo per i flussi; chi è stato avviato prima di `bind`, chi ha avviato il processo e le altre applicazioni trovano il file, ma la connessione è rifiutata;
- prese di rete ed `epoll` appartengono a un solo processo: quelli avviati e le copie create con `fork` non li ricevono. Di un `eventfd` ricevono una copia, che poi cambia da sola;
- la porta locale scelta con `bind` prima di `connect` si ignora;
- una porta TCP occupata si scopre con `listen`, non con `bind`;
- le opzioni che cambiano solo tempi e spazio si accettano senza effetto, le altre danno `ENOPROTOOPT`.

## File

Il programma vede solo le cartelle ricevute, nei percorsi scelti da chi lo avvia; la radice elenca queste e nient'altro. Esistono in più `/dev/tty`, se c'è un terminale, `/dev/ptmx` per [crearne uno](terminale.md#terminali-creati-da-un-programma), [`/dev/dsp`](#suono), se c'è il servizio audio, `/dev/null`, `/dev/zero`, `/dev/nova/memoria`, se chi avvia il programma gli consegna una memoria condivisa, `/dev/random` e `/dev/urandom`. Ogni file sembra leggibile, modificabile ed eseguibile: decide poi il servizio dei file. Le cartelle hanno permessi `0700`.

Di sé stesso, e di nessun altro, un programma trova:

| Percorso | Contenuto |
|---|---|
| `/proc/self/exe` | Il programma: si legge, e si può eseguire di nuovo |
| `/proc/self/fd/N`, `/dev/fd/N`, `/dev/stdin`, `/dev/stdout`, `/dev/stderr` | Un file già aperto. Un file di un disco si riapre dal suo percorso, una memoria con i diritti richiesti, il resto è lo stesso flusso |
| `/proc/self/maps` | Indirizzi in uso e permessi, senza i nomi dei file. `glibc` vi cerca i limiti dello stack |
| `/proc/self/stat`, `/proc/self/statm` | Nome, memoria e tempo del processore. Ciò che NOVA OS non misura vale zero |
| `/proc/version`, `/sys/devices/system/cpu/online` | Le risposte di `uname`, e i processori disponibili |

`/proc/<numero del processo>` equivale a `/proc/self`. L'elenco di `/proc` non c'è: comandi come `ps` non funzionano.

## Suono

I programmi suonano e registrano con ALSA, senza configurazione, oppure con `/dev/dsp`, l'interfaccia OSS. Per ALSA esiste una scheda di nome `NOVA`; la libreria è quella contenuta nell'applicazione, con i suoi file `/usr/share/alsa`. I motivi sono nelle decisioni [0188](../decisions/0188-suono-dei-programmi-linux.md) e [0192](../decisions/0192-suono-linux-alsa.md).

| Aspetto | Valori |
|---|---|
| Campioni | 8 bit senza segno, 16 e 32 bit con segno. Gli altri formati li converte la libreria di ALSA; con OSS diventano 16 bit, e la risposta lo dice |
| Canali | 1 o 2 |
| Campioni al secondo | Da 4000 a 192000, convertiti in 48000 con una curva che passa per i campioni ricevuti |
| Attesa | Al massimo 160 ms di suono, o meno se il programma chiede blocchi più piccoli. Con ALSA almeno 40 ms |
| Errori | `EACCES` senza il permesso, `ENODEV` senza una scheda, `ENOENT` senza il servizio audio |

Con OSS, senza altre richieste, il dispositivo riceve 8000 campioni al secondo, su un canale e a 8 bit, come su Linux.

Limiti:

- la memoria del dispositivo non si può usare con `mmap`: la libreria di ALSA la sostituisce, ma un programma che la usa direttamente non suona;
- con ALSA un programma in ritardo produce silenzio, senza l'errore che riceverebbe su Linux; mancano la pausa e la possibilità di riscrivere suono già consegnato;
- con OSS il suono parte sempre appena c'è: `SNDCTL_DSP_SETTRIGGER` si accetta senza effetto;
- le regolazioni di `/dev/mixer` e di ALSA non esistono: decide il servizio audio;
- riducendo i campioni al secondo, per esempio da 96000 a 48000, i suoni più acuti possono lasciare un disturbo, perché manca un filtro;
- mancano il protocollo proprio di PipeWire e i suoni con più di due canali.

### PulseAudio

I programmi che usano PulseAudio, direttamente o attraverso la libreria `libpulse`, funzionano senza configurazione. Chi ha il servizio audio trova nella variabile `PULSE_SERVER` l'indirizzo di una presa: risponde `compat/nova-linux-pulse`, nello stesso processo. I motivi sono nella decisione [0232](../decisions/0232-pulseaudio-per-i-programmi-linux.md).

| Aspetto | Valori |
|---|---|
| Campioni | 8, 16, 24 e 32 bit e virgola mobile, su 1 o 2 canali |
| Flussi | Al massimo 32 insieme per ogni programma |
| Funzioni | Riproduzione, registrazione, pausa, fine attesa, svuotamento, volume e silenzio del flusso, posizione e ritardo |
| Dispositivi | Uno per ascoltare e uno per registrare, entrambi «NOVA». Il loro volume non si cambia da un programma |
| Microfono | Senza il permesso, «accesso negato» |

Il suono avanza quando il programma chiama il sistema. Chi calcola a lungo senza farlo può sentire interruzioni.

## Finestre

Un'applicazione con `finestre = sì` nel [manifesto](../apps/pacchetti.md) apre finestre con il protocollo Wayland, versione stabile di `xdg-shell`. Trova la presa da sé, con le variabili `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY` e `XDG_SESSION_TYPE`. Trova anche `WGPU_BACKEND=vulkan`: OpenGL non c'è, e alcuni programmi lo cercherebbero prima di accettare un componente che disegna con il processore. I motivi sono nella decisione [0231](../decisions/0231-finestre-dei-programmi-linux.md).

| Aspetto | Come funziona |
|---|---|
| Immagini | Memoria condivisa con `memfd_create`, 32 bit per pixel. Si copiano appena consegnate |
| Cornice | Quella di NOVA OS, con i suoi pulsanti. Le superfici interne e i menu si disegnano dentro la finestra |
| Tastiera | Il carattere scritto è quello della disposizione scelta dall'utente. La descrizione consegnata al programma parte dalla tastiera americana e impara i caratteri dai tasti premuti: fino ad allora le scorciatoie seguono quella americana ([decisione 0338](../decisions/0338-brave.md)) |
| Puntatore e tocco | Pulsanti, rotellina e dita. Chi non conosce il tocco riceve i movimenti del puntatore |
| Appunti | Testi fino a 1 MiB, copiati e incollati con Ctrl+V. «Incolla» da un menu richiede il permesso di leggere gli appunti. Lo stesso vale per chi usa `ext_data_control_v1` ([decisione 0318](../decisions/0318-incollare-nei-programmi-linux-e-nel-terminale.md)) |
| Trascinamento | Dentro la stessa finestra, con il mouse o con il dito. Provati testo e schede di GTK 3. Esc annulla, Ctrl copia e Maiusc sposta ([decisione 0281](../decisions/0281-trascinamento-nei-programmi-linux.md)). Un testo si copia da e verso le altre applicazioni; un documento arriva da RustyFiles come `file:///documenti/…`, se il programma può già leggere i documenti ([decisione 0385](../decisions/0385-trascinamento-tra-applicazioni.md)) |
| Aprire e salvare | Chi usa `zenity` o il portale di Linux apre la finestra di sistema e riceve il percorso di un file nei Documenti. Serve il permesso di leggerli (decisioni [0321](../decisions/0321-scegliere-un-file-nei-programmi-linux.md) e [0322](../decisions/0322-portale-per-scegliere-un-file.md)) |
| Ingrandimento | Il programma sa di quanto ingrandire. Se consegna un'immagine più piccola, si allarga |

Se può modificare i documenti, un programma con finestre comincia dalla cartella `/documenti`; preferenze e file temporanei restano in `/dati` ([decisione 0310](../decisions/0310-programmi-linux-con-vulkan.md)).

Limiti:

- niente X11, OpenGL e blocco del puntatore. Vulkan funziona solo se il pacchetto contiene un componente che disegna con il processore, come per [WordCraft](../apps/artcraft.md);
- verso le altre applicazioni si trascinano solo testi. Immagini e testi con formattazione passano solo tra finestre dello stesso programma;
- dalla finestra per i file se ne sceglie uno alla volta; i messaggi affidati a `zenity` non si mostrano;
- immagini e testi con formattazione si copiano solo dentro lo stesso programma;
- un menu non può uscire dalla finestra: si sposta o si accorcia;
- le finestre appartengono al processo che si è collegato, non a quelli che avvia;
- se il servizio grafico si interrompe, il programma perde la connessione;
- la forma del puntatore è una di quelle di NOVA OS. Chi ne anima uno proprio riceve lo stesso il ritmo di uno schermo.

## Prove

- `cargo test --package nova-linux-abi`: programmi malformati, stack, regole della memoria confrontate pagina per pagina con un modello, nomi delle chiamate;
- `cargo nova run --scenario linux`: lo stesso programma, compilato per Linux con indirizzi variabili e fissi, usa libreria standard, memoria, tempo, file, altri programmi e richieste errate; poi codici di uscita, accessi vietati, stack esaurito, file inadatti e avvio senza autorizzazione;
- `cargo nova run --scenario linux-dinamico`: le stesse prove con la libreria C di Ubuntu, `glibc`, collegata in modo dinamico;
- `cargo nova run --scenario linux-pacchetti`: la shell e le sue librerie installate come applicazione, con e senza il permesso di usare la rete;
- `cargo nova run --scenario linux-comandi` e `linux-strumenti`: i [programmi di Ubuntu](programmi-provati.md), avviati da `bash`;
- `cargo nova run --scenario linux-shell`: la shell `dash` e i comandi `cat`, `tr`, `wc` e `head` di Ubuntu eseguono uno script con cicli, funzioni, flussi, sostituzioni e segnali;
- `cargo test --package nova-linux-wayland`: finestra, tasti, tocco, appunti, trascinamento, e mille connessioni con richieste a caso, che non devono interrompere nulla;
- `cargo test --package nova-linux-pulse`: riproduzione, ritardi, pausa, fine, posizioni, microfono negato, e duemila connessioni con richieste a caso;
- `cargo test --package nova-linux-bus`: scelta, rinuncia, filtri, nomi proposti, richieste errate, e ventimila messaggi alterati a caso;
- `cargo nova run --scenario trascinamento`: un testo e un documento passano tra un programma per Linux e RustyFiles, affiancati; prima un tentativo annullato con Esc e uno lasciato dove non si scrive;
- `cargo nova run --scenario linux-finestre`: un programma senza librerie grafiche apre una finestra dalla scrivania; testo, appunti, trascinamento, clic, tocco, menu, affiancamento e chiusura, confrontati pixel per pixel con ciò che deve apparire;
- `cargo nova run --scenario wordcraft`: il programma ufficiale [WordCraft](../apps/artcraft.md) si apre, riceve del testo e salva un documento, riletto poi su Linux. Serve prima `cargo nova craft wordcraft --test`;
- `cargo nova run --scenario gridcraft`, `deckcraft` e `pdfcraft`: un foglio e una presentazione salvati dalla finestra di sistema e riletti, e un PDF aperto. Serve prima `cargo nova craft <nome> --test`;
- lo scenario di ognuna delle altre [applicazioni di ArtCraft](../apps/artcraft.md), con il suo nome: si apre e si chiude;
- `cargo nova run --scenario notepadrr`: il programma ufficiale [NotepadRR](../apps/notepadrr.md) salva un testo con la finestra di sistema, chiesta al portale. Serve prima `cargo nova craft notepadrr --test`;
- `cargo nova run --scenario claude-code`: il programma ufficiale [Claude Code](../apps/claude-code.md) si apre in RustyTerminal e riceve del testo. Serve prima `cargo nova claude-code`;
- `cargo nova run --scenario linux-terminale`: `bash`, `less` e `nano` di Ubuntu usati da un [terminale](terminale.md);
- `cargo nova run --scenario linux-rete`: con entrambe le librerie C e una rete simulata, connessioni e messaggi verso l'esterno, tempi massimi, connessioni rifiutate, nomi, servizi locali con IPv4 e IPv6 usati anche da un altro processo, un solo thread che serve più connessioni con `epoll`, e `select`; senza il canale la rete è negata;
- `cargo nova run --scenario linux-audio`: suoni in quattro formati, scritti da un programma di prova, da `cat`, da `aplay` e con il protocollo di PulseAudio, confrontati campione per campione con ciò che esce dalla scheda; richieste errate e attese; microfono prima negato, poi registrato da `arecord`. Quello simulato è più veloce di uno vero, quindi la prova ammette che manchino periodi interi;
- `cargo nova run --scenario linux-segnali`: con entrambe le librerie C, funzioni con registri vettoriali e stack propri, segnali bloccati e attesi, letture e attese interrotte o ricominciate, timer, invii tra thread, verso programmi avviati e verso chi li ha avviati;
- `cargo nova run --scenario linux-thread`: con entrambe le librerie C, blocchi contesi, attese con scadenza, flussi tra thread, file e altri programmi usati insieme, thread che proseguono mentre uno aspetta il disco, 100 thread in successione, fine del programma con un thread ancora attivo.
