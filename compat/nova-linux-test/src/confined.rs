//! Un processo che rinuncia a tutto prima di leggere un contenuto non fidato, con gli stessi passi di un browser: utenti,
//! processi e rete propri, nessuna cartella, nessun privilegio, un filtro sulle chiamate. Poi tenta di uscirne.

use std::ffi::{c_int, c_long, c_void};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::process::{Command, exit};
use std::sync::mpsc;
use std::{env, ptr, thread};

use nova_abi::Call;

use crate::processes::wait_for;
use crate::shared::{PACKETS, Socket, show};
use crate::signals::{Information, handle};
use crate::{FAULT, INVALID, PAGE, Pages, READ, by_machine, code, syscall};

/// Numeri delle chiamate.
const CONNECT: c_long = by_machine(42, 203);
const SOCKET: c_long = by_machine(41, 198);
const CLONE: c_long = by_machine(56, 220);
const KILL: c_long = by_machine(62, 129);
const GETPPID: c_long = by_machine(110, 173);
const CAPGET: c_long = by_machine(125, 90);
const CAPSET: c_long = by_machine(126, 91);
const PRCTL: c_long = by_machine(157, 167);
const CHROOT: c_long = by_machine(161, 51);
const GETTID: c_long = by_machine(186, 178);
const OPENAT: c_long = by_machine(257, 56);
const UNSHARE: c_long = by_machine(272, 97);
const SECCOMP: c_long = by_machine(317, 277);

const PERMISSION: i32 = 1;

const OWN_USERS: c_int = 0x1000_0000;
const OWN_PROCESSES: c_int = 0x2000_0000;
const OWN_NETWORK: c_int = 0x4000_0000;
/// Memoria e radice in comune, e attesa; poi il segnale alla fine.
const FOR_A_MOMENT: c_int = 0x100 | 0x200 | 0x4000 | 17;
/// Dati del thread propri. `musl` non permette di chiederli.
const OWN_DATA: c_int = if cfg!(target_env = "musl") {
    0
} else {
    0x8_0000
};
const WANTS_SENDER: c_int = 16;

/// Un errore che nessuna di queste chiamate dà, scelto dal filtro.
const CHOSEN: i32 = 77;
const TEXT: &str = "contenuto affidato alla pagina";

unsafe extern "C" {
    fn clone(
        function: extern "C" fn(*mut c_void) -> c_int,
        stack: *mut c_void,
        options: c_int,
        argument: *mut c_void,
        ...
    ) -> c_int;
}

fn call(number: c_long, arguments: [c_long; 3]) -> io::Result<c_long> {
    let [first, second, third] = arguments;
    // SAFETY: chi la usa passa indirizzi di memoria propria, o errati apposta.
    let result = unsafe { syscall(number, first, second, third, 0_i64, 0_i64) };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// Un nuovo processo con una copia della memoria. Zero per lui.
fn copy(options: c_int) -> io::Result<c_int> {
    /// Segnale alla fine.
    const CHILD: c_int = 17;
    call(CLONE, [(options | CHILD).into(), 0, 0]).map(|number| number as c_int)
}

pub(crate) fn check() -> io::Result<()> {
    for name in ["user", "pid", "net"] {
        assert!(fs::metadata(format!("/proc/self/ns/{name}")).is_ok());
    }
    // Così si chiede se i filtri esistono.
    assert_eq!(code(call(PRCTL, [22, 2, 0])), FAULT);
    assert_eq!(code(call(SECCOMP, [1, 1, 0])), FAULT);
    assert_eq!(
        code(call(
            CHROOT,
            [c"/proc/self/fdinfo/".as_ptr().addr() as c_long, 0, 0]
        )),
        PERMISSION
    );

    fs::write("recinto.txt", TEXT)?;
    let [near, far] = Socket::pair(PACKETS)?;
    near.set(WANTS_SENDER, &[1])?;
    let mut early = File::open("recinto.txt")?;
    early.seek(SeekFrom::Start(10))?;
    // Il processo isolato non lo conosce finché non lo dichiara.
    // SAFETY: non ha argomenti.
    let user = unsafe { getuid() };
    let child = copy(OWN_USERS | OWN_PROCESSES | OWN_NETWORK)?;
    if child == 0 {
        drop(near);
        exit(settle(&far, &early, user).unwrap());
    }
    drop(far);
    assert_eq!(near.receive_files()?.2, child as u32);
    let (data, _, page, _) = near.receive_files()?;
    assert_eq!(data, b"pagina");
    // Il numero vero, che la pagina non conosce.
    assert!(page > 1 && page != child as u32);

    // Un file aperto adesso, e memoria che la pagina può solo guardare.
    let late = File::open("recinto.txt")?;
    let path = "/dev/shm/recinto";
    let mut whole = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    whole.write_all(b"da guardare")?;
    whole.set_len(PAGE as u64)?;
    let only_read = File::open(path)?;
    let common = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open("/dev/shm/recinto-2")?;
    common.set_len(PAGE as u64)?;
    near.send_files(
        b"file",
        &[late.as_raw_fd(), only_read.as_raw_fd(), common.as_raw_fd()],
    )?;
    fs::remove_file("recinto.txt")?;
    assert_eq!(near.receive(16, 0)?, b"provato");
    assert_eq!(show(&common, 0, PAGE)?.content()[5], 55);
    assert_eq!(wait_for(child), 21);
    println!("Processo senza permessi provato");
    Ok(())
}

/// Il processo che prepara le pagine. È il primo tra quelli che vede.
fn settle(far: &Socket, early: &File, user: u32) -> io::Result<i32> {
    assert_eq!((std::process::id(), call(GETTID, [0; 3])?), (1, 1));
    assert_eq!(call(GETPPID, [0; 3])?, 0);
    fs::write("/proc/self/setgroups", "deny")?;
    for name in ["uid_map", "gid_map"] {
        fs::write(format!("/proc/self/{name}"), format!("{user} {user} 1"))?;
    }
    far.send_files(b"primo", &[])?;
    // Di nuovo, come chi ha perso i privilegi eseguendo un altro programma.
    call(UNSHARE, [OWN_USERS.into(), 0, 0])?;
    let is_nova = fs::read_to_string("/proc/version")?.contains("NOVA");
    let mut allowed = privileges()?;
    assert!(allowed[1] >> 18 & 1 == 1 && allowed[1] >> 21 & 1 == 1);

    lose_root();
    // Neanche i percorsi relativi portano più da qualche parte.
    for path in [
        "/dati/recinto.txt",
        "recinto.txt",
        "/dev/shm/recinto",
        "/proc",
        "/dev/null",
    ] {
        assert!(File::open(path).is_err() && File::create(path).is_err());
    }
    // Ciò che era aperto si legge ancora, dalla stessa posizione.
    let mut rest = String::new();
    (&*early).read_to_string(&mut rest)?;
    assert_eq!(rest, TEXT[10..]);
    assert_eq!(early.metadata()?.len(), TEXT.len() as u64);

    let page = copy(OWN_PROCESSES)?;
    if page == 0 {
        exit(run_page(far, early, is_nova).unwrap());
    }
    // I privilegi si lasciano, e non tornano.
    let before = allowed;
    allowed = [0; 6];
    set_privileges(&allowed)?;
    assert_eq!(privileges()?[..2], [0, 0]);
    assert_eq!(code(set_privileges(&before)), PERMISSION);
    assert_eq!(code(copy(OWN_PROCESSES)), PERMISSION);
    assert_eq!(watch(page)?, [17, 1, page, 20]);
    lower_limit()?;
    assert_eq!(wait_for(page), 20);
    Ok(21)
}

/// Un limite si abbassa, si rilegge e non si rialza.
fn lower_limit() -> io::Result<()> {
    const PRLIMIT: c_long = by_machine(302, 261);
    const DATA: c_long = 2;
    let place = |limit: &[u64; 2]| limit.as_ptr().addr() as c_long;
    let set = |new: c_long, old: c_long| {
        // SAFETY: legge e scrive solo i due limiti.
        match unsafe { syscall(PRLIMIT, 0_i64, DATA, new, old) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    };
    let (lower, mut now) = ([1 << 33, 1 << 34], [0; 2]);
    set(place(&lower), 0)?;
    let now_place = now.as_mut_ptr().addr() as c_long;
    set(0, now_place)?;
    assert_eq!(std::hint::black_box(now), lower);
    assert_eq!(code(set(place(&[1 << 33, 1 << 35]), 0)), PERMISSION);
    assert_eq!(code(set(place(&[1 << 35, 1 << 34]), 0)), INVALID);
    Ok(())
}

/// Attende la fine di un processo senza raccoglierne l'esito: segnale, motivo, numero ed esito.
fn watch(process: c_int) -> io::Result<[c_int; 4]> {
    const WAITID: c_long = by_machine(247, 95);
    const ONE: c_long = 1;
    const ENDED_AND_KEEP: c_long = 0x0100_0004;
    let mut information = [0_i32; 32];
    let address = information.as_mut_ptr().addr() as c_long;
    // SAFETY: scrive solo nella memoria indicata, che basta.
    let result = unsafe { syscall(WAITID, ONE, process, address, ENDED_AND_KEEP, 0_i64) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok([0, 2, 4, 6].map(|index| information[index]))
}

/// Rinuncia alle cartelle come Chromium: lo fa un processo che ha in comune la radice, e finisce subito.
fn lose_root() {
    extern "C" fn act(_: *mut c_void) -> c_int {
        let results = [
            // SAFETY: i testi terminano con uno zero.
            unsafe { syscall(CHROOT, c"/proc/self/fdinfo/".as_ptr()) },
            // SAFETY: come sopra.
            unsafe { syscall(by_machine(80, 49), c"/".as_ptr()) },
        ];
        // Senza passare dall'uscita del programma, che è in comune.
        // SAFETY: termina il processo.
        unsafe { syscall(by_machine(60, 93), c_long::from(results != [0, 0])) };
        1
    }
    let mut stack = vec![0_u128; 4096];
    let mut data = [0_u128; 32];
    let top = stack.as_mut_ptr_range().end.cast();
    let none = ptr::null_mut::<c_int>();
    // SAFETY: questo processo attende che l'altro finisca, e i suoi dati e lo stack bastano a due chiamate.
    let child = unsafe {
        clone(
            act,
            top,
            FOR_A_MOMENT | OWN_DATA,
            ptr::null_mut(),
            none,
            data.as_mut_ptr(),
            none,
        )
    };
    assert!(child > 0, "{}", io::Error::last_os_error());
    assert_eq!(wait_for(child), 0);
}

fn header() -> [u32; 2] {
    [0x2008_0522, 0]
}

/// In uso, concessi ed ereditabili, prima la metà bassa.
fn privileges() -> io::Result<[u32; 6]> {
    let (header, mut result) = (header(), [0; 6]);
    call(
        CAPGET,
        [
            header.as_ptr().addr() as c_long,
            result.as_mut_ptr().addr() as c_long,
            0,
        ],
    )?;
    Ok(result)
}

fn set_privileges(new: &[u32; 6]) -> io::Result<()> {
    let header = header();
    call(
        CAPSET,
        [
            header.as_ptr().addr() as c_long,
            new.as_ptr().addr() as c_long,
            0,
        ],
    )
    .map(drop)
}

#[repr(C)]
struct Program {
    length: u16,
    steps: *const [u16; 4],
}

/// Vieta `openat`, trasforma `kill` in un segnale e dà un errore scelto a `getppid`.
fn filter() -> io::Result<()> {
    const LOAD: u16 = 0x20;
    const IS_EQUAL: u16 = 0x15;
    const RETURN: u16 = 0x06;
    let steps: [[u16; 4]; 8] = [
        [LOAD, 0, 0, 0],
        [IS_EQUAL, 3, OPENAT as u16, 0],
        [IS_EQUAL, 3, KILL as u16, 0],
        [IS_EQUAL, 3, GETPPID as u16, 0],
        [RETURN, 0, 0, 0x7fff],
        [RETURN, 0, PERMISSION as u16, 5],
        [RETURN, 0, 7, 3],
        [RETURN, 0, CHOSEN as u16, 5],
    ];
    let program = Program {
        length: steps.len() as u16,
        steps: steps.as_ptr(),
    };
    call(SECCOMP, [1, 1, (&raw const program).addr() as c_long]).map(drop)
}

/// Una chiamata vietata arriva qui, e questa funzione ne sceglie il risultato.
extern "C" fn answer(_: c_int, information: *const Information, context: *const c_void) {
    /// Posizione del risultato tra i registri salvati.
    const RESULT: usize = if cfg!(target_arch = "aarch64") {
        23
    } else {
        5 + 13
    };
    // SAFETY: chi chiama consegna informazioni valide.
    let information = unsafe { &*information };
    let context = context.cast::<u64>().cast_mut();
    // SAFETY: come sopra, e solo questa funzione le usa.
    let value = unsafe { &mut *context.add(RESULT) };
    // Su ARM64 quel registro contiene ancora il primo argomento, su x86-64 il numero della chiamata.
    let expected = by_machine(KILL, 1) as u64;
    assert!((information.code, information.error, *value) == (1, 7, expected));
    *value = 1234;
}

fn run_page(far: &Socket, early: &File, is_nova: bool) -> io::Result<i32> {
    const SYSTEM: c_int = 31;
    assert_eq!((std::process::id(), call(GETTID, [0; 3])?), (1, 1));
    set_privileges(&[0; 6])?;
    assert_eq!(code(filter()), crate::ACCESS);
    call(PRCTL, [38, 1, 0])?;
    // Un filtro errato non si accetta.
    let empty = Program {
        length: 0,
        steps: ptr::null(),
    };
    assert_eq!(
        code(call(PRCTL, [22, 2, (&raw const empty).addr() as c_long])),
        INVALID
    );
    handle(SYSTEM, answer, 0)?;
    let (sender, receiver) = mpsc::channel::<()>();
    let (results, result) = mpsc::channel();
    // Il filtro vale anche per i thread che ci sono già.
    let other = thread::spawn(move || {
        receiver.recv().unwrap();
        // Non ogni libreria C apre i file con questa chiamata.
        let path = c"/dev/null".as_ptr().addr() as c_long;
        results.send(code(call(OPENAT, [-100, path, 0]))).unwrap();
    });
    filter()?;
    sender.send(()).unwrap();
    assert_eq!(result.recv().unwrap(), PERMISSION);
    other.join().unwrap();
    assert_eq!(call(PRCTL, [21, 0, 0])?, 2);

    assert_eq!(code(call(GETPPID, [0; 3])), CHOSEN);
    assert_eq!(call(KILL, [1, 0, 0])?, 1234);
    far.send_files(b"pagina", &[])?;

    let (data, files, ..) = far.receive_files()?;
    assert_eq!((&data[..], files.len()), (&b"file"[..], 3));
    let mut text = String::new();
    (&files[0]).read_to_string(&mut text)?;
    assert_eq!(text, TEXT);
    let mut part = [0; 9];
    files[0].read_exact_at(&mut part, 0)?;
    assert_eq!(
        (&part, early.metadata()?.size()),
        (b"contenuto", TEXT.len() as u64)
    );
    let mut pages = Pages::map(ptr::null_mut(), PAGE, READ, 2, files[0].as_raw_fd(), 0)?;
    assert_eq!(&pages.content()[..9], b"contenuto");
    let mut pages = Pages::map(ptr::null_mut(), PAGE, READ, 1, files[1].as_raw_fd(), 0)?;
    assert_eq!(&pages.content()[..11], b"da guardare");
    assert_eq!(code(show(&files[1], 0, PAGE)), crate::ACCESS);
    assert!((&files[1]).write_all(b"no").is_err());
    show(&files[2], 0, PAGE)?.content()[5] = 55;

    // Lavorare si può ancora.
    assert_eq!(thread::spawn(|| 5).join().unwrap(), 5);
    let mut heap = vec![1_u8; 5 << 20];
    heap[4 << 20] = 2;
    if is_nova {
        escape();
    } else {
        assert!(call(SOCKET, [2, 1, 0]).is_ok());
    }
    far.send_files(b"provato", &[])?;
    Ok(20)
}

/// Codice ostile, che scavalca il traduttore e chiama il kernel di NOVA OS.
fn escape() {
    for family in [2, 10] {
        assert!(
            call(SOCKET, [family, 1, 0])
                .and_then(|file| call(CONNECT, [file, 0, 16]))
                .is_err()
        );
    }
    assert!(copy(0).is_err());
    assert!(Command::new(env::args().next().unwrap()).spawn().is_err());
    let mut place = [0_u64; 16];
    let address = place.as_mut_ptr().addr() as u64;
    let mut refused = 0;
    for number in (0..64).filter_map(Call::from_number) {
        if number.is_open_to_confined() {
            continue;
        }
        refused += 1;
        for handle in 0..2048_u64 {
            let result: u64;
            // SAFETY: il kernel rifiuta la chiamata prima di guardarne gli argomenti, e conserva gli altri registri.
            #[cfg(target_arch = "x86_64")]
            unsafe {
                std::arch::asm!(
                    "int {vector}",
                    vector = const nova_abi::VECTOR,
                    inlateout("rax") number as u64 => result,
                    in("rdi") handle,
                    in("rsi") address,
                    in("rdx") address,
                );
            }
            // SAFETY: come sopra.
            #[cfg(target_arch = "aarch64")]
            unsafe {
                std::arch::asm!(
                    "svc #{vector}",
                    vector = const nova_abi::VECTOR,
                    in("x8") number as u64,
                    inlateout("x0") handle => result,
                    in("x1") address,
                    in("x2") address,
                );
            }
            assert_eq!(
                nova_abi::decode(result),
                Err(nova_abi::CallError::Rights),
                "{number:?}"
            );
        }
    }
    assert!(refused > 20 && place == [0; 16]);
}

unsafe extern "C" {
    fn getuid() -> u32;
}
