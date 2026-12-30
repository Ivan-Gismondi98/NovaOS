//! Chiamate al kernel scelte a caso, con argomenti in gran parte plausibili e da più thread insieme.
//!
//! Il kernel può rifiutarle tutte, o terminare il programma se usa memoria che ha restituito. Non deve
//! interrompersi, conservare risorse alla fine del processo o scrivere dove non gli è stato chiesto.

use core::sync::atomic::{AtomicU64, Ordering};

use nova_abi::{
    Call, FOREVER, MAX_SHARED_PAGES, MESSAGE_VERSION, PLACED_END, PLACED_START, RECORD_VERSION,
    Rights, START_VERSION, THREAD_VERSION,
};

use crate::PAGE;
use crate::behavior::Behavior;

/// Fine degli indirizzi dei programmi.
const USER_END: u64 = 1 << 47;
const WORDS: usize = PAGE / 8;
/// Attesa massima, in nanosecondi.
const MAX_WAIT: u64 = 20_000;

/// Memoria indicata al kernel, che la legge e la scrive mentre i thread la cambiano.
#[repr(align(4096))]
struct Pages([AtomicU64; 4 * WORDS]);

static POOL: Pages = Pages([const { AtomicU64::new(0) }; 4 * WORDS]);
/// Memoria che nessuna chiamata indica, subito dopo quella.
static UNTOUCHED: Pages = Pages([const { AtomicU64::new(MARK) }; 4 * WORDS]);
const MARK: u64 = 0x5a5a_a5a5_0ff0_f00f;

/// Handle ottenuti per ogni [`Class`], anche già chiusi.
static HANDLES: [[AtomicU64; 6]; Class::COUNT] =
    [const { [const { AtomicU64::new(0) }; 6] }; Class::COUNT];
/// Memoria ottenuta, anche già restituita.
static MAPPED: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
/// Altri risultati, come gli indirizzi per i dispositivi.
static NUMBERS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

/// Tipi di oggetto. Un handle ricevuto da altri finisce in un tipo a caso.
#[derive(Clone, Copy)]
enum Class {
    Event,
    Channel,
    Reader,
    Writer,
    Taker,
    Sender,
    Pages,
    Memory,
    Program,
    Process,
    Thread,
    Device,
    Control,
}

impl Class {
    const COUNT: usize = Self::Control as usize + 1;
}

/// Chiamate riuscite almeno una volta, un bit ciascuna.
static ACCEPTED: AtomicU64 = AtomicU64::new(0);

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        // SplitMix64: ogni seme, anche zero, dà una sequenza diversa.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ value >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ value >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ value >> 31
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn one_in(&mut self, times: u64) -> bool {
        self.below(times) == 0
    }

    fn pick<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len() as u64) as usize]
    }

    fn known(&mut self, values: &[AtomicU64]) -> u64 {
        values[self.below(values.len() as u64) as usize].load(Ordering::Relaxed)
    }

    fn handle(&mut self, class: Class) -> u64 {
        self.known(&HANDLES[class as usize])
    }

    fn any_handle(&mut self) -> u64 {
        let class = self.below(Class::COUNT as u64) as usize;
        self.known(&HANDLES[class])
    }

    fn keep_handle(&mut self, class: Class, handle: u64) {
        self.keep(&HANDLES[class as usize], handle);
    }

    fn keep(&mut self, values: &[AtomicU64], value: u64) {
        values[self.below(values.len() as u64) as usize].store(value, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Any,
    /// Un handle di qualunque tipo.
    Handle,
    Of(Class),
    /// Memoria del programma, da leggere o scrivere.
    Address,
    Mapped,
    Placed,
    /// Byte, spesso multipli di una pagina.
    Length,
    /// Numeri piccoli: posizioni, quantità, scelte.
    Small,
    Rights,
    Time,
    Message,
    Record,
    /// Dove mettere memoria condivisa che cresce.
    Pages,
    Start,
    Thread,
    Handles,
    /// File di un programma minimo.
    Program,
    Number,
    /// Posizione nella configurazione di un dispositivo.
    Register,
}

fn kinds(call: Call) -> [Kind; 3] {
    use Kind::{
        Address, Any, Handle, Handles, Length, Mapped, Message, Number, Of, Pages, Placed, Program,
        Record, Register, Rights, Small, Start, Thread, Time,
    };
    match call {
        Call::Exit
        | Call::ExitThread
        | Call::Yield
        | Call::Now
        | Call::Date
        | Call::CreateEvent
        | Call::CreatePages
        | Call::Confine => [Any; 3],
        Call::Log => [Address, Length, Any],
        Call::Sleep => [Time, Any, Any],
        Call::Map | Call::CreateMemory => [Length, Any, Any],
        Call::Unmap => [Mapped, Length, Any],
        Call::Close | Call::Revoke => [Handle, Any, Any],
        Call::Signal => [Of(Class::Event), Any, Any],
        Call::Stop | Call::GetOutcome => [Of(Class::Process), Any, Any],
        Call::GetUsage => [Of(Class::Process), Address, Any],
        Call::CorrectDate | Call::SetProfile | Call::Suspend => [Handle, Number, Any],
        Call::SetFocus => [Handle, Of(Class::Process), Any],
        Call::OpenDevice => [Of(Class::Device), Any, Any],
        Call::Duplicate => [Handle, Rights, Any],
        Call::Wait => [Handles, Small, Time],
        Call::CreateChannel | Call::CreatePipe | Call::CreateQueue => [Address, Any, Any],
        Call::Send | Call::Receive => [Of(Class::Channel), Message, Time],
        Call::Start => [Of(Class::Program), Start, Any],
        Call::ReadConfiguration => [Of(Class::Device), Register, Any],
        Call::ConnectInterrupt => [Of(Class::Control), Small, Any],
        Call::ReadPort => [Of(Class::Control), Small, Any],
        Call::WritePort => [Of(Class::Control), Small, Small],
        Call::Random => [Address, Small, Any],
        Call::WatchMemory => [Of(Class::Event), Number, Number],
        Call::MapRegisters => [Of(Class::Control), Small, Address],
        Call::MapDeviceMemory => [Of(Class::Control), Length, Address],
        Call::MapMemory => [Of(Class::Memory), Small, Address],
        Call::AttachMemory => [Of(Class::Control), Of(Class::Memory), Any],
        Call::DetachMemory => [Of(Class::Control), Number, Any],
        Call::GetMemoryAddress => [Of(Class::Control), Number, Length],
        Call::MapScreen => [Of(Class::Control), Address, Any],
        Call::CreateThread => [Thread, Any, Any],
        Call::WaitAddress => [Address, Small, Time],
        Call::WakeAddress | Call::SetThreadPointer => [Address, Any, Any],
        Call::ReadPipe => [Of(Class::Reader), Address, Length],
        Call::WritePipe => [Of(Class::Writer), Address, Length],
        Call::SendRecord => [Of(Class::Sender), Record, Any],
        Call::TakeRecord => [Of(Class::Taker), Record, Any],
        Call::PlacePages => [Pages, Any, Any],
        Call::SealPages => [Of(Class::Pages), Any, Any],
        Call::CreateProgram => [Program, Length, Any],
        Call::PlaceMemory | Call::ProtectMemory => [Placed, Length, Small],
        Call::RedirectCalls => [Address, Address, Any],
        Call::InterruptProgram => [Address, Handles, Any],
        Call::GetInterrupted => [Address, Any, Any],
    }
}

fn address_of(word: &AtomicU64) -> u64 {
    word.as_ptr().addr() as u64
}

/// Un indirizzo della memoria di prova, qualche volta vicino alla fine o non allineato.
fn pool_address(random: &mut Random) -> u64 {
    let start = address_of(&POOL.0[0]);
    match random.below(8) {
        0 => start + random.below(4 * PAGE as u64),
        1 => start + 4 * PAGE as u64 - 8 * random.below(4),
        _ => start + 8 * random.below(4 * WORDS as u64),
    }
}

/// Riempie una parte della memoria di prova e ne restituisce l'indirizzo.
fn write_pool(random: &mut Random, words: &[u64]) -> u64 {
    let first = random.below((POOL.0.len() - words.len()) as u64) as usize;
    for (target, word) in POOL.0[first..].iter().zip(words) {
        target.store(*word, Ordering::Relaxed);
    }
    address_of(&POOL.0[first])
}

fn pair(low: u64, high: u64) -> u64 {
    low & 0xffff_ffff | high << 32
}

fn length(random: &mut Random) -> u64 {
    match random.below(4) {
        0 => random.below(2 * PAGE as u64),
        1 => PAGE as u64 * random.below(600),
        _ => PAGE as u64 * (1 + random.below(4)),
    }
}

fn any(random: &mut Random) -> u64 {
    match random.below(8) {
        0 => random.any_handle(),
        1 => random.known(&MAPPED),
        2 => random.known(&NUMBERS),
        3 => pool_address(random),
        4 => length(random),
        5 => random.next() >> random.below(64),
        _ => {
            let edge = random.pick(&[
                0,
                1,
                PAGE as u64,
                1 << 32,
                PLACED_START,
                PLACED_END,
                USER_END,
                1 << 63,
                0xffff_8000_0000_0000,
                0xffff_ffff_8000_0000,
                0_u64.wrapping_sub(PAGE as u64),
                0,
                run as *const () as u64,
            ]);
            edge.wrapping_add(random.below(17)).wrapping_sub(8)
        }
    }
}

/// `generation` limita i processi avviati da altri processi.
fn argument(random: &mut Random, kind: Kind, generation: u64) -> u64 {
    // Un'attesa troppo lunga fermerebbe la prova, quindi quel valore non è mai scelto a caso.
    if !matches!(kind, Kind::Time) && random.one_in(10) {
        return any(random);
    }
    match kind {
        Kind::Any => any(random),
        Kind::Handle => random.any_handle(),
        Kind::Of(class) => random.handle(class),
        Kind::Register => 4 * random.below(70),
        Kind::Number => random.known(&NUMBERS),
        Kind::Program => write_pool(random, &PROGRAM),
        Kind::Address => match random.below(8) {
            0 => random.known(&MAPPED),
            _ => pool_address(random),
        },
        Kind::Mapped => random.known(&MAPPED),
        Kind::Placed => PLACED_START + PAGE as u64 * random.below(64),
        Kind::Length => length(random),
        Kind::Small => random.below(8),
        Kind::Rights => random.next() & random.next() & 0xfff | u64::from(Rights::DUPLICATE.0),
        Kind::Time => random.below(MAX_WAIT),
        Kind::Handles => {
            // I primi tipi si possono attendere.
            let handles = [(); 8].map(|()| {
                let class = random.below(4) as usize;
                random.known(&HANDLES[class])
            });
            write_pool(random, &handles)
        }
        Kind::Message => {
            let count = if random.one_in(3) { random.below(6) } else { 0 };
            let words = [
                pair(MESSAGE_VERSION.into(), count),
                pool_address(random),
                random.below(1100),
                random.any_handle(),
                random.any_handle(),
                random.any_handle(),
                random.any_handle(),
                random.next(),
                random.next(),
            ];
            write_pool(random, &words)
        }
        Kind::Record => {
            let count = random.below(4);
            let handles = [(); 3].map(|()| random.any_handle());
            let words = [
                pair(RECORD_VERSION.into(), random.pick(&[0, 0, 0, 1, 2, 3])),
                // Ciò che arriva deve restare nella memoria di prova.
                address_of(&POOL.0[0]) + random.below(2 * PAGE as u64),
                random.below(2 * PAGE as u64),
                address_of(&POOL.0[0]) + random.below(2 * PAGE as u64),
                random.below(100),
                write_pool(random, &handles),
                count,
            ];
            write_pool(random, &words)
        }
        Kind::Pages => {
            let words = [
                random.handle(Class::Pages),
                argument(random, Kind::Placed, generation),
                length(random),
                random.pick(&[0, 1, 7, 600, MAX_SHARED_PAGES - 3]),
                random.below(8),
            ];
            write_pool(random, &words)
        }
        Kind::Start => {
            let behavior = if generation < 2 {
                Behavior::RandomCalls
            } else {
                Behavior::Normal
            };
            let handle = if random.one_in(2) {
                0
            } else {
                random.any_handle()
            };
            let words = [
                pair(START_VERSION.into(), random.below(20)),
                random.below(400),
                behavior as u64,
                encode(generation + 1, random.next()),
                handle,
                // Con pochissimo tempo di processore non finirebbero mai.
                pair(random.below(5), random.pick(&[0, 200, 1000, 1100])),
                pair(random.below(6), random.below(9)),
            ];
            write_pool(random, &words)
        }
        Kind::Thread => {
            let entry = if random.one_in(4) {
                USER_END + random.next() % USER_END
            } else {
                other_thread as *const () as u64
            };
            let words = [
                pair(THREAD_VERSION.into(), random.below(20)),
                entry,
                encode(generation, random.next()),
                0,
            ];
            write_pool(random, &words)
        }
    }
}

/// Un programma che termina subito, da un solo segmento eseguibile.
const PROGRAM: [u64; 17] = [
    u64::from_le_bytes(*b"\x7fELF\x02\x01\x01\0"),
    0,
    // Indipendente dall'indirizzo, per x86-64, versione 1.
    3 | 62 << 16 | 1 << 32,
    // Prima istruzione.
    0x80,
    // Posizione della tabella dei segmenti.
    0x40,
    0,
    // Lunghezza dell'intestazione e di ogni segmento.
    64 << 32 | 56 << 48,
    1,
    // Leggibile ed eseguibile.
    1 | 5 << 32,
    0,
    0,
    0,
    17 * 8,
    17 * 8,
    PAGE as u64,
    0,
    // xor eax, eax; int 0x80
    0x80cd_c031,
];

const GENERATION_SHIFT: u32 = 56;

fn encode(generation: u64, seed: u64) -> u64 {
    generation << GENERATION_SHIFT | seed >> (64 - GENERATION_SHIFT)
}

fn choose(random: &mut Random) -> u64 {
    match random.below(16) {
        // Altrimenti il processo raggiungerebbe subito i suoi limiti.
        0..=2 => Call::Close as u64,
        3 => Call::Unmap as u64,
        _ if random.one_in(100) => any(random),
        // Le successive a queste correggono la data, sospendono il computer o usano le sue porte.
        _ => match random.below(51) {
            number @ 0..46 => number,
            number => number - 46 + Call::CreateQueue as u64,
        },
    }
}

/// Esegue una chiamata e ne conserva il risultato, utile alle successive.
fn step(random: &mut Random, generation: u64) {
    let number = choose(random);
    make_call(random, number, generation);
}

/// Chiamate utili solo a chi usa un dispositivo.
const DEVICE_CALLS: [Call; 9] = [
    Call::ReadConfiguration,
    Call::MapRegisters,
    Call::ConnectInterrupt,
    Call::MapDeviceMemory,
    Call::CreateMemory,
    Call::AttachMemory,
    Call::GetMemoryAddress,
    Call::DetachMemory,
    Call::Unmap,
];

fn make_call(random: &mut Random, number: u64, generation: u64) {
    let call = Call::from_number(number);
    let kinds = call.map_or([Kind::Any; 3], kinds);
    let mut arguments = kinds.map(|kind| argument(random, kind, generation));
    match call {
        // Finirebbe subito la prova.
        Some(Call::Exit | Call::ExitThread) => return,
        // Rifiuterebbe quasi tutte le successive: vedere `run`.
        Some(Call::Confine) => return,
        // Un testo breve potrebbe essere valido, e riempire il registro.
        Some(Call::Log) => arguments[1] = arguments[1].max(64),
        Some(Call::Unmap) if is_ours(arguments[0]) => return,
        _ => {}
    }
    // SAFETY: il kernel può togliere solo memoria ottenuta da questo file, a cui il programma non accede, e scrivere
    // solo in quella e in `POOL`, usata con operazioni atomiche. Un argomento a caso che indicasse per errore altra
    // memoria del programma lo farebbe terminare, e la prova lo ammette.
    let result = unsafe { nova_rt::call(number, arguments) };
    let (Some(call), Ok(value)) = (call, result) else {
        return;
    };
    ACCEPTED.fetch_or(1 << number, Ordering::Relaxed);
    let class = match call {
        Call::Duplicate => HANDLES.iter().position(|kept| {
            kept.iter()
                .any(|handle| handle.load(Ordering::Relaxed) == arguments[0])
        }),
        Call::CreateEvent | Call::ConnectInterrupt => Some(Class::Event as usize),
        Call::Start => Some(Class::Process as usize),
        Call::CreateMemory => Some(Class::Memory as usize),
        Call::CreatePages => Some(Class::Pages as usize),
        Call::CreateThread => Some(Class::Thread as usize),
        Call::CreateProgram => Some(Class::Program as usize),
        _ => None,
    };
    if let Call::OpenDevice = call {
        // Uno solo per volta può usarlo: chi ci riesce prova anche le altre chiamate.
        let kept = &HANDLES[Class::Control as usize];
        kept.iter()
            .for_each(|handle| handle.store(value, Ordering::Relaxed));
        for _ in 0..100 {
            let number = random.pick(&DEVICE_CALLS) as u64;
            make_call(random, number, generation);
        }
    } else if let Some(class) = class {
        random.keep(&HANDLES[class], value);
    }
    match call {
        Call::Map | Call::MapRegisters | Call::MapDeviceMemory | Call::MapMemory => {
            random.keep(&MAPPED, value);
        }
        Call::PlaceMemory => random.keep(&MAPPED, arguments[0]),
        Call::AttachMemory | Call::GetMemoryAddress => random.keep(&NUMBERS, value),
        Call::CreateChannel | Call::CreatePipe | Call::CreateQueue => {
            let classes = match call {
                Call::CreateChannel => [Class::Channel; 2],
                Call::CreateQueue => [Class::Taker, Class::Sender],
                _ => [Class::Reader, Class::Writer],
            };
            for (class, word) in classes.into_iter().zip(from_pool(arguments[0])) {
                random.keep_handle(class, word.load(Ordering::Relaxed));
            }
        }
        Call::PlacePages => {
            if let Some(address) = from_pool(arguments[0]).get(1) {
                random.keep(&MAPPED, address.load(Ordering::Relaxed));
            }
        }
        Call::TakeRecord => {
            let header = from_pool(arguments[1]);
            if let Some(handles) = header.get(5) {
                for word in from_pool(handles.load(Ordering::Relaxed)).iter().take(3) {
                    let class = random.below(Class::COUNT as u64) as usize;
                    random.keep(&HANDLES[class], word.load(Ordering::Relaxed));
                }
            }
        }
        Call::Receive => {
            for word in from_pool(arguments[1]).iter().skip(3).take(4) {
                let class = random.below(Class::COUNT as u64) as usize;
                random.keep(&HANDLES[class], word.load(Ordering::Relaxed));
            }
        }
        _ => {}
    }
}

/// Le parole della memoria di prova da un indirizzo in poi; nessuna se è altrove.
fn from_pool(address: u64) -> &'static [AtomicU64] {
    let offset = address.wrapping_sub(address_of(&POOL.0[0]));
    if !offset.is_multiple_of(8) {
        return &[];
    }
    POOL.0.get((offset / 8) as usize..).unwrap_or_default()
}

/// Memoria del programma stesso, che non proviene da una chiamata.
fn is_ours(address: u64) -> bool {
    address.abs_diff(address_of(&POOL.0[0])) < 64 << 20
}

extern "C" fn other_thread(argument: u64) -> ! {
    let mut random = Random(argument);
    for _ in 0..200 {
        step(&mut random, argument >> GENERATION_SHIFT);
    }
    // SAFETY: nulla di questo stack è condiviso.
    unsafe { nova_rt::thread::exit() }
}

/// `argument` riunisce il seme e quanti processi separano questo dal kernel.
pub(crate) fn run(handle: u64, argument: u64) {
    let generation = argument >> GENERATION_SHIFT;
    let mut random = Random(argument);
    HANDLES[Class::Channel as usize][0].store(handle, Ordering::Relaxed);
    if generation == 0 {
        receive_objects(handle);
    }
    // Alcuni lavorano chiusi in un recinto, con i numeri degli handle che avevano.
    if argument % 20 == 7 {
        assert!(nova_rt::process::confine().is_ok(), "recinto rifiutato");
    }
    let steps = if generation == 0 { 8000 } else { 300 };
    for _ in 0..steps {
        step(&mut random, generation);
    }
    let is_intact = |word: &AtomicU64| word.load(Ordering::Relaxed) == MARK;
    assert!(
        UNTOUCHED.0.iter().all(is_intact),
        "il kernel ha scritto altrove"
    );
    if generation == 0 && argument.is_multiple_of(20) {
        let accepted = ACCEPTED.load(Ordering::Relaxed).count_ones();
        let _ = nova_rt::log_format(format_args!(
            "Chiamate riuscite almeno una volta: {accepted} su 51"
        ));
    }
}

/// Il kernel invia un programma e, qualche volta, un dispositivo.
fn receive_objects(handle: u64) {
    let header = &POOL.0[..9];
    header[0].store(pair(MESSAGE_VERSION.into(), 4), Ordering::Relaxed);
    let arguments = [handle, address_of(&header[0]), FOREVER];
    // SAFETY: il kernel scrive soltanto nella memoria di prova.
    let result = unsafe { nova_rt::call(Call::Receive as u64, arguments) };
    assert!(result.is_ok(), "oggetti non ricevuti: {result:?}");
    let objects = [
        (Class::Program, Rights::START),
        (Class::Device, Rights::OPEN | Rights::USE_MEMORY),
    ];
    for ((class, rights), source) in objects.into_iter().zip(&header[3..]) {
        let handle = source.load(Ordering::Relaxed);
        for (index, target) in HANDLES[class as usize].iter().enumerate() {
            let rights = rights | Rights::DUPLICATE | Rights::TRANSFER;
            let arguments = [handle, rights.0.into(), 0];
            // SAFETY: la chiamata non usa memoria.
            let copy = unsafe { nova_rt::call(Call::Duplicate as u64, arguments) };
            // L'originale resta: se è chiuso o revocato, le copie mostrano che cosa accade.
            let handle = if index == 0 {
                handle
            } else {
                copy.unwrap_or(0)
            };
            target.store(handle, Ordering::Relaxed);
        }
    }
}
