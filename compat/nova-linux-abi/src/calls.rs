//! Numeri, nomi ed errori delle chiamate di Linux. I numeri sono quelli di x86-64, per ogni processore: gli altri li
//! traduce [`crate::Machine`].

/// Errori che un programma può ricevere, con i numeri di Linux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum Errno {
    /// Operazione vietata in questo momento.
    Permission = 1,
    NotFound = 2,
    /// Processo inesistente.
    Search = 3,
    /// Un segnale ha interrotto l'attesa.
    Interrupted = 4,
    Io = 5,
    TooLong = 7,
    /// Non è un programma eseguibile.
    NotProgram = 8,
    /// Il dispositivo non esiste, come il terminale di un programma che non ne ha.
    NoTerminal = 6,
    /// Descrittore errato.
    BadFile = 9,
    /// Nessun processo avviato da attendere.
    NoChild = 10,
    TryAgain = 11,
    NoMemory = 12,
    Access = 13,
    /// Indirizzo non accessibile.
    Fault = 14,
    /// Il dispositivo è già in uso.
    Busy = 16,
    Exists = 17,
    /// Le due cartelle appartengono a servizi diversi.
    OtherDevice = 18,
    NoDevice = 19,
    NotDirectory = 20,
    IsDirectory = 21,
    Invalid = 22,
    TooManyFiles = 24,
    /// L'operazione richiede un terminale.
    NotTerminal = 25,
    TooLarge = 27,
    NoSpace = 28,
    /// Il file non ha una posizione, come un flusso.
    NoPosition = 29,
    ReadOnly = 30,
    /// Nessuno legge più il flusso.
    Pipe = 32,
    /// Lo spazio per il risultato non basta.
    Range = 34,
    NameTooLong = 36,
    /// Il blocco di un file non è possibile, o sono troppi.
    NoLock = 37,
    /// Chiamata non supportata.
    NoCall = 38,
    NotEmpty = 39,
    /// L'operazione non è possibile nello stato attuale del dispositivo.
    BadState = 77,
    NotSocket = 88,
    /// La presa non è collegata e manca il destinatario.
    DestinationRequired = 89,
    /// Il messaggio è troppo lungo.
    MessageSize = 90,
    /// Opzione sconosciuta.
    NoOption = 92,
    /// Protocollo non supportato.
    NoProtocol = 93,
    /// Tipo di presa sconosciuto.
    NoSocketKind = 94,
    NotSupported = 95,
    /// Tipo di indirizzi non supportato, per una presa o per la sua destinazione.
    NoFamily = 97,
    AddressInUse = 98,
    AddressNotAvailable = 99,
    NetworkDown = 100,
    Unreachable = 101,
    /// L'altra parte ha interrotto la connessione.
    Reset = 104,
    NoBuffers = 105,
    AlreadyConnected = 106,
    NotConnected = 107,
    TimedOut = 110,
    Refused = 111,
    /// Una connessione iniziata prima non è ancora pronta.
    Already = 114,
    /// La connessione è iniziata e prosegue da sola.
    InProgress = 115,
}

/// Valore da lasciare nel registro del risultato.
#[must_use]
pub fn encode(result: Result<u64, Errno>) -> u64 {
    result.unwrap_or_else(|error| u64::from(error as u16).wrapping_neg())
}

/// Nome della chiamata, se esiste in Linux.
#[must_use]
pub fn name(number: u64) -> Option<&'static str> {
    const FIRST_NEW: u64 = 424;
    let (names, index) = match number.checked_sub(FIRST_NEW) {
        Some(index) => (NEW_NAMES, index),
        None => (NAMES, number),
    };
    names
        .split_ascii_whitespace()
        .nth(usize::try_from(index).ok()?)
}

/// Dal numero 0.
const NAMES: &str = "
    read write open close stat fstat lstat poll lseek mmap
    mprotect munmap brk rt_sigaction rt_sigprocmask rt_sigreturn ioctl pread64 pwrite64 readv
    writev access pipe select sched_yield mremap msync mincore madvise shmget
    shmat shmctl dup dup2 pause nanosleep getitimer alarm setitimer getpid
    sendfile socket connect accept sendto recvfrom sendmsg recvmsg shutdown bind
    listen getsockname getpeername socketpair setsockopt getsockopt clone fork vfork execve
    exit wait4 kill uname semget semop semctl shmdt msgget msgsnd
    msgrcv msgctl fcntl flock fsync fdatasync truncate ftruncate getdents getcwd
    chdir fchdir rename mkdir rmdir creat link unlink symlink readlink
    chmod fchmod chown fchown lchown umask gettimeofday getrlimit getrusage sysinfo
    times ptrace getuid syslog getgid setuid setgid geteuid getegid setpgid
    getppid getpgrp setsid setreuid setregid getgroups setgroups setresuid getresuid setresgid
    getresgid getpgid setfsuid setfsgid getsid capget capset rt_sigpending rt_sigtimedwait rt_sigqueueinfo
    rt_sigsuspend sigaltstack utime mknod uselib personality ustat statfs fstatfs sysfs
    getpriority setpriority sched_setparam sched_getparam sched_setscheduler sched_getscheduler
    sched_get_priority_max sched_get_priority_min sched_rr_get_interval mlock
    munlock mlockall munlockall vhangup modify_ldt pivot_root _sysctl prctl arch_prctl adjtimex
    setrlimit chroot sync acct settimeofday mount umount2 swapon swapoff reboot
    sethostname setdomainname iopl ioperm create_module init_module delete_module get_kernel_syms
    query_module quotactl
    nfsservctl getpmsg putpmsg afs_syscall tuxcall security gettid readahead setxattr lsetxattr
    fsetxattr getxattr lgetxattr fgetxattr listxattr llistxattr flistxattr removexattr lremovexattr
    fremovexattr
    tkill time futex sched_setaffinity sched_getaffinity set_thread_area io_setup io_destroy
    io_getevents io_submit
    io_cancel get_thread_area lookup_dcookie epoll_create epoll_ctl_old epoll_wait_old
    remap_file_pages getdents64 set_tid_address restart_syscall
    semtimedop fadvise64 timer_create timer_settime timer_gettime timer_getoverrun timer_delete
    clock_settime clock_gettime clock_getres
    clock_nanosleep exit_group epoll_wait epoll_ctl tgkill utimes vserver mbind set_mempolicy
    get_mempolicy
    mq_open mq_unlink mq_timedsend mq_timedreceive mq_notify mq_getsetattr kexec_load waitid add_key
    request_key
    keyctl ioprio_set ioprio_get inotify_init inotify_add_watch inotify_rm_watch migrate_pages openat
    mkdirat mknodat
    fchownat futimesat newfstatat unlinkat renameat linkat symlinkat readlinkat fchmodat faccessat
    pselect6 ppoll unshare set_robust_list get_robust_list splice tee sync_file_range vmsplice
    move_pages
    utimensat epoll_pwait signalfd timerfd_create eventfd fallocate timerfd_settime timerfd_gettime
    accept4 signalfd4
    eventfd2 epoll_create1 dup3 pipe2 inotify_init1 preadv pwritev rt_tgsigqueueinfo perf_event_open
    recvmmsg
    fanotify_init fanotify_mark prlimit64 name_to_handle_at open_by_handle_at clock_adjtime syncfs
    sendmmsg setns getcpu
    process_vm_readv process_vm_writev kcmp finit_module sched_setattr sched_getattr renameat2 seccomp
    getrandom memfd_create
    kexec_file_load bpf execveat userfaultfd membarrier mlock2 copy_file_range preadv2 pwritev2
    pkey_mprotect
    pkey_alloc pkey_free statx io_pgetevents rseq";

/// Dal numero 424.
const NEW_NAMES: &str = "
    pidfd_send_signal io_uring_setup io_uring_enter io_uring_register open_tree move_mount fsopen
    fsconfig fsmount fspick pidfd_open clone3 close_range openat2 pidfd_getfd faccessat2
    process_madvise epoll_pwait2 mount_setattr quotactl_fd landlock_create_ruleset landlock_add_rule
    landlock_restrict_self memfd_secret process_mrelease futex_waitv set_mempolicy_home_node cachestat
    fchmodat2 map_shadow_stack futex_wake futex_wait futex_requeue";

macro_rules! numbers {
    ($($constant:ident = $number:literal $name:literal,)*) => {
        /// Numeri delle chiamate che NOVA OS riconosce.
        pub mod number {
            $(#[doc = $name] pub const $constant: u64 = $number;)*
        }

        #[cfg(test)]
        const KNOWN: &[(u64, &str)] = &[$(($number, $name),)*];
    };
}

numbers! {
    READ = 0 "read",
    WRITE = 1 "write",
    OPEN = 2 "open",
    CLOSE = 3 "close",
    STAT = 4 "stat",
    FSTAT = 5 "fstat",
    LSTAT = 6 "lstat",
    POLL = 7 "poll",
    LSEEK = 8 "lseek",
    MMAP = 9 "mmap",
    MPROTECT = 10 "mprotect",
    MUNMAP = 11 "munmap",
    BRK = 12 "brk",
    RT_SIGACTION = 13 "rt_sigaction",
    RT_SIGPROCMASK = 14 "rt_sigprocmask",
    RT_SIGRETURN = 15 "rt_sigreturn",
    IOCTL = 16 "ioctl",
    PREAD64 = 17 "pread64",
    PWRITE64 = 18 "pwrite64",
    READV = 19 "readv",
    WRITEV = 20 "writev",
    ACCESS = 21 "access",
    PIPE = 22 "pipe",
    SELECT = 23 "select",
    SCHED_YIELD = 24 "sched_yield",
    GETPRIORITY = 140 "getpriority",
    SETPRIORITY = 141 "setpriority",
    SCHED_GETPARAM = 143 "sched_getparam",
    SCHED_GETSCHEDULER = 145 "sched_getscheduler",
    MREMAP = 25 "mremap",
    MINCORE = 27 "mincore",
    MADVISE = 28 "madvise",
    DUP = 32 "dup",
    DUP2 = 33 "dup2",
    PAUSE = 34 "pause",
    NANOSLEEP = 35 "nanosleep",
    GETITIMER = 36 "getitimer",
    ALARM = 37 "alarm",
    SETITIMER = 38 "setitimer",
    GETPID = 39 "getpid",
    CLONE = 56 "clone",
    SOCKET = 41 "socket",
    CONNECT = 42 "connect",
    ACCEPT = 43 "accept",
    SENDTO = 44 "sendto",
    RECVFROM = 45 "recvfrom",
    SENDMSG = 46 "sendmsg",
    RECVMSG = 47 "recvmsg",
    SHUTDOWN = 48 "shutdown",
    BIND = 49 "bind",
    LISTEN = 50 "listen",
    GETSOCKNAME = 51 "getsockname",
    GETPEERNAME = 52 "getpeername",
    SOCKETPAIR = 53 "socketpair",
    SETSOCKOPT = 54 "setsockopt",
    GETSOCKOPT = 55 "getsockopt",
    FORK = 57 "fork",
    VFORK = 58 "vfork",
    EXECVE = 59 "execve",
    EXIT = 60 "exit",
    WAIT4 = 61 "wait4",
    KILL = 62 "kill",
    UNAME = 63 "uname",
    FCNTL = 72 "fcntl",
    FLOCK = 73 "flock",
    FSYNC = 74 "fsync",
    FDATASYNC = 75 "fdatasync",
    TRUNCATE = 76 "truncate",
    FTRUNCATE = 77 "ftruncate",
    GETCWD = 79 "getcwd",
    CHDIR = 80 "chdir",
    FCHDIR = 81 "fchdir",
    RENAME = 82 "rename",
    MKDIR = 83 "mkdir",
    RMDIR = 84 "rmdir",
    CREAT = 85 "creat",
    LINK = 86 "link",
    UNLINK = 87 "unlink",
    SYMLINK = 88 "symlink",
    READLINK = 89 "readlink",
    CHMOD = 90 "chmod",
    FCHMOD = 91 "fchmod",
    UMASK = 95 "umask",
    GETTIMEOFDAY = 96 "gettimeofday",
    GETRLIMIT = 97 "getrlimit",
    GETRUSAGE = 98 "getrusage",
    SYSINFO = 99 "sysinfo",
    GETUID = 102 "getuid",
    GETGID = 104 "getgid",
    GETEUID = 107 "geteuid",
    GETEGID = 108 "getegid",
    SETPGID = 109 "setpgid",
    GETPPID = 110 "getppid",
    GETPGRP = 111 "getpgrp",
    SETSID = 112 "setsid",
    GETRESUID = 118 "getresuid",
    GETRESGID = 120 "getresgid",
    GETPGID = 121 "getpgid",
    GETSID = 124 "getsid",
    CAPGET = 125 "capget",
    CAPSET = 126 "capset",
    RT_SIGPENDING = 127 "rt_sigpending",
    RT_SIGTIMEDWAIT = 128 "rt_sigtimedwait",
    RT_SIGSUSPEND = 130 "rt_sigsuspend",
    SIGALTSTACK = 131 "sigaltstack",
    STATFS = 137 "statfs",
    FSTATFS = 138 "fstatfs",
    PRCTL = 157 "prctl",
    ARCH_PRCTL = 158 "arch_prctl",
    SETRLIMIT = 160 "setrlimit",
    CHROOT = 161 "chroot",
    SYNC = 162 "sync",
    GETTID = 186 "gettid",
    TKILL = 200 "tkill",
    TIME = 201 "time",
    FUTEX = 202 "futex",
    SCHED_GETAFFINITY = 204 "sched_getaffinity",
    EPOLL_CREATE = 213 "epoll_create",
    GETDENTS64 = 217 "getdents64",
    SETXATTR = 188 "setxattr",
    LSETXATTR = 189 "lsetxattr",
    FSETXATTR = 190 "fsetxattr",
    GETXATTR = 191 "getxattr",
    LGETXATTR = 192 "lgetxattr",
    FGETXATTR = 193 "fgetxattr",
    LISTXATTR = 194 "listxattr",
    LLISTXATTR = 195 "llistxattr",
    FLISTXATTR = 196 "flistxattr",
    REMOVEXATTR = 197 "removexattr",
    LREMOVEXATTR = 198 "lremovexattr",
    FREMOVEXATTR = 199 "fremovexattr",
    SET_TID_ADDRESS = 218 "set_tid_address",
    FADVISE64 = 221 "fadvise64",
    CLOCK_GETTIME = 228 "clock_gettime",
    CLOCK_GETRES = 229 "clock_getres",
    CLOCK_NANOSLEEP = 230 "clock_nanosleep",
    EXIT_GROUP = 231 "exit_group",
    EPOLL_WAIT = 232 "epoll_wait",
    EPOLL_CTL = 233 "epoll_ctl",
    TGKILL = 234 "tgkill",
    WAITID = 247 "waitid",
    OPENAT = 257 "openat",
    MKDIRAT = 258 "mkdirat",
    NEWFSTATAT = 262 "newfstatat",
    UNLINKAT = 263 "unlinkat",
    RENAMEAT = 264 "renameat",
    LINKAT = 265 "linkat",
    SYMLINKAT = 266 "symlinkat",
    READLINKAT = 267 "readlinkat",
    FCHMODAT = 268 "fchmodat",
    FACCESSAT = 269 "faccessat",
    PSELECT6 = 270 "pselect6",
    PPOLL = 271 "ppoll",
    SET_ROBUST_LIST = 273 "set_robust_list",
    INOTIFY_INIT = 253 "inotify_init",
    INOTIFY_ADD_WATCH = 254 "inotify_add_watch",
    INOTIFY_RM_WATCH = 255 "inotify_rm_watch",
    UTIMENSAT = 280 "utimensat",
    TIMERFD_CREATE = 283 "timerfd_create",
    EPOLL_PWAIT = 281 "epoll_pwait",
    EVENTFD = 284 "eventfd",
    FALLOCATE = 285 "fallocate",
    TIMERFD_SETTIME = 286 "timerfd_settime",
    TIMERFD_GETTIME = 287 "timerfd_gettime",
    ACCEPT4 = 288 "accept4",
    EVENTFD2 = 290 "eventfd2",
    EPOLL_CREATE1 = 291 "epoll_create1",
    DUP3 = 292 "dup3",
    PIPE2 = 293 "pipe2",
    INOTIFY_INIT1 = 294 "inotify_init1",
    UNSHARE = 272 "unshare",
    PREADV = 295 "preadv",
    PWRITEV = 296 "pwritev",
    PRLIMIT64 = 302 "prlimit64",
    SENDMMSG = 307 "sendmmsg",
    RENAMEAT2 = 316 "renameat2",
    SECCOMP = 317 "seccomp",
    GETRANDOM = 318 "getrandom",
    MEMFD_CREATE = 319 "memfd_create",
    PREADV2 = 327 "preadv2",
    PWRITEV2 = 328 "pwritev2",
    STATX = 332 "statx",
    RSEQ = 334 "rseq",
    PIDFD_OPEN = 434 "pidfd_open",
    CLONE3 = 435 "clone3",
    CLOSE_RANGE = 436 "close_range",
    FACCESSAT2 = 439 "faccessat2",
    EPOLL_PWAIT2 = 441 "epoll_pwait2",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_numbers() {
        for (number, expected) in KNOWN {
            assert_eq!(name(*number), Some(*expected));
        }
        assert_eq!(NAMES.split_ascii_whitespace().count(), 335);
        assert_eq!((name(334), name(335)), (Some("rseq"), None));
        assert_eq!(
            (name(424), name(435)),
            (Some("pidfd_send_signal"), Some("clone3"))
        );
        assert_eq!(name(453), Some("map_shadow_stack"));
        assert_eq!((name(457), name(u64::MAX)), (None, None));
    }

    #[test]
    fn errors_are_negative_numbers() {
        assert_eq!(encode(Ok(7)), 7);
        assert_eq!(encode(Err(Errno::NoCall)) as i64, -38);
    }
}
