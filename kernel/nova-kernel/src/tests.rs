//! Prove da eseguire in QEMU, scelte con il parametro di avvio `prova=<nome>`.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use nova_boot_protocol::BootInfo;
use nova_hal::{Access, Fault, Outcome, PAGE_SIZE};

use crate::memory::{self, Pages};
use crate::{boot_data, heap, panic};

/// Contenuto del modulo che tools/nova-dev aggiunge all'immagine nella prova `dati`.
const TEST_MODULE: &[u8] = b"modulo di prova di NOVA OS\n";

pub(crate) fn requested<'a>(info: &BootInfo<'a>) -> Option<&'a str> {
    match info.command_line() {
        Ok(text) => text
            .split_ascii_whitespace()
            .find_map(|option| option.strip_prefix("prova=")),
        Err(error) => {
            println!("Parametri di avvio ignorati: {error:?}");
            None
        }
    }
}

/// Esegue la prova e chiude QEMU con il suo esito.
pub(crate) fn run(name: &str, info: &BootInfo<'_>) -> ! {
    panic::exit_emulator_on_panic();
    match name {
        "avvio" => {}
        "dati" => check_module(info),
        "panic" => panic!("panic richiesto dalla prova"),
        "interruzione" => nova_hal::provoke(Fault::Breakpoint),
        "divisione" => expect_exception(Fault::DivideByZero),
        "istruzione" => expect_exception(Fault::InvalidInstruction),
        "indirizzo" => expect_exception(Fault::InvalidAddress),
        "pagina" => expect_exception(Fault::UnmappedMemory),
        "scrittura" => expect_exception(Fault::WriteToCode),
        "esecuzione" => expect_exception(Fault::ExecuteData),
        "stack" => expect_exception(Fault::StackOverflow),
        "memoria" => check_memory(),
        "liberata" => read_freed_page(),
        "guardia" => write_below_pages(),
        "mappa-codice" => write_code_through_direct_map(info),
        "mappa-dati" => execute_direct_map(info),
        "utente" => {
            read(user_page(Access::READ_WRITE));
            panic!("il kernel legge le pagine utente");
        }
        "utente-codice" => {
            nova_hal::provoke(Fault::ExecuteAt(user_page(Access::READ_EXECUTE)));
            panic!("il kernel esegue le pagine utente");
        }
        _ => panic!("prova sconosciuta: {name}"),
    }
    println!("NOVA OS: prova completata");
    nova_hal::exit_emulator(Outcome::Success)
}

fn expect_exception(fault: Fault) {
    nova_hal::provoke(fault);
    panic!("il processore non ha segnalato l'errore: {fault:?}");
}

fn check_module(info: &BootInfo<'_>) {
    let mut modules = match info.modules() {
        Ok(modules) => modules,
        Err(error) => panic!("moduli non validi: {error:?}"),
    };
    let Some(module) = modules.find(|module| module.name == "prova") else {
        panic!("modulo di prova assente");
    };
    assert!(
        boot_data::read(info, module.range) == TEST_MODULE,
        "contenuto del modulo diverso da quello atteso"
    );
}

fn check_memory() {
    let frames = match memory::check_every_frame() {
        Ok(frames) => frames,
        Err(frame) => panic!("pagina fisica alterata o persa: {frame:#x}"),
    };
    assert!(memory::free_frames() == frames, "pagine non restituite");
    println!("Pagine fisiche provate: {frames}");

    check_pages();
    assert!(memory::free_frames() <= frames, "pagine restituite in più");
    check_heap();
}

/// Assegna e libera pagine virtuali di dimensioni diverse, in ordine sparso.
fn check_pages() {
    // La prima assegnazione crea tabelle di pagina che restano: si misura da qui in poi.
    drop(new_pages(1));
    let before = memory::free_frames();
    let mut kept: Vec<(Pages, u8)> = Vec::with_capacity(64);
    let mut random = Random(1);
    for round in 0..2000_u32 {
        let value = round.to_le_bytes()[0];
        if kept.len() == 64 || (random.next().is_multiple_of(3) && !kept.is_empty()) {
            let index = random.below(kept.len());
            let (mut pages, value) = kept.swap_remove(index);
            assert!(
                pages.bytes_mut().iter().all(|byte| *byte == value),
                "contenuto delle pagine alterato"
            );
        } else {
            let mut pages = new_pages(1 + random.below(4) as u64);
            assert!(
                pages.bytes_mut().iter().all(|byte| *byte == 0),
                "pagine non azzerate"
            );
            pages.bytes_mut().fill(value);
            kept.push((pages, value));
        }
    }
    drop(kept);
    assert!(
        memory::free_frames() == before,
        "pagine perse o restituite due volte"
    );
    assert!(
        Pages::new(1 << 38, Access::READ_WRITE).is_err(),
        "assegnata più memoria di quella presente"
    );
    // Le tabelle create prima dell'errore restano, le pagine tornano disponibili.
    assert!(
        before - memory::free_frames() < 1024,
        "pagine perse dopo un errore"
    );
    println!("Pagine virtuali provate");
}

fn new_pages(count: u64) -> Pages {
    match Pages::new(count * PAGE_SIZE, Access::READ_WRITE) {
        Ok(pages) => pages,
        Err(error) => panic!("pagine non assegnate: {error:?}"),
    }
}

fn check_heap() {
    let (used, _) = heap::usage();
    let mut random = Random(2);
    let mut map: BTreeMap<usize, Box<[usize]>> = BTreeMap::new();
    for _ in 0..20_000 {
        let key = random.below(500);
        if let Some(old) = map.remove(&key) {
            assert!(old.iter().all(|value| *value == key), "heap alterato");
        } else {
            let mut values = Vec::new();
            values.resize(1 + random.below(200), key);
            map.insert(key, values.into_boxed_slice());
        }
    }
    drop(map);
    assert!(heap::usage().0 == used, "memoria dello heap non restituita");

    // Un blocco grande fa crescere lo heap; uno oltre il limite fallisce senza danni.
    let (_, before) = heap::usage();
    let large: Vec<u8> = Vec::with_capacity(4 * 1024 * 1024);
    assert!(heap::usage().1 > before, "lo heap non è cresciuto");
    drop(large);
    let mut impossible: Vec<u8> = Vec::new();
    assert!(
        impossible.try_reserve(heap::MAX_SIZE as usize).is_err(),
        "limite dello heap ignorato"
    );
    assert!(heap::usage().0 == used, "memoria dello heap non restituita");
    println!("Heap provato: {} KiB mappati", heap::usage().1 / 1024);
}

fn read_freed_page() {
    let pages = new_pages(1);
    let address = pages.start();
    // Il primo accesso fa memorizzare la traduzione al processore: la rimozione deve scartarla.
    read(address);
    drop(pages);
    read(address);
    panic!("la pagina liberata è ancora accessibile");
}

fn write_below_pages() {
    let pages = new_pages(1);
    // SAFETY: l'indirizzo non è mappato: la scrittura provoca l'eccezione attesa.
    unsafe { ((pages.start() - 1) as *mut u8).write_volatile(0) };
    panic!("la pagina di protezione è accessibile");
}

/// Il codice del kernel compare anche nella mappa diretta, dove non deve essere scrivibile.
fn write_code_through_direct_map(info: &BootInfo<'_>) {
    let address = info.direct_map_offset() + info.kernel().physical.start();
    // SAFETY: l'indirizzo è in sola lettura: la scrittura provoca l'eccezione attesa.
    unsafe { (address as *mut u8).write_volatile(0) };
    panic!("il codice del kernel è modificabile dalla mappa diretta");
}

fn execute_direct_map(info: &BootInfo<'_>) {
    // Lì si trova codice valido, ma non deve essere eseguibile.
    let address = info.direct_map_offset() + info.kernel().physical.start();
    nova_hal::provoke(Fault::ExecuteAt(address));
    panic!("la mappa diretta è eseguibile");
}

fn user_page(access: Access) -> u64 {
    const ADDRESS: u64 = 0x40_0000;
    if let Err(error) = memory::map_user_test_page(ADDRESS, access) {
        panic!("pagina utente non mappata: {error:?}");
    }
    ADDRESS
}

fn read(address: u64) {
    // SAFETY: legge un byte di una pagina assegnata oppure provoca l'eccezione attesa dalla prova.
    unsafe { (address as *const u8).read_volatile() };
}

/// Sequenza ripetibile di numeri, non adatta alla sicurezza.
struct Random(u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        self.next() as usize % limit
    }
}
