//! Prove da eseguire in QEMU, scelte con il parametro di avvio `prova=<nome>`.

mod suspend;

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use core::time::Duration;

use nova_abi::{Outcome as ProgramOutcome, PROCESS_THREADS, Profile};
use nova_boot_protocol::BootInfo;
use nova_hal::{Access, Fault, Lock, Outcome, PAGE_SIZE};
use nova_iommu::Tables;
use nova_memory::Budget;
use nova_scheduler::{Affinity, Class, Limits, Place, WINDOW};
use nova_supervision::system::RESTART_CODE;

use crate::channel::{self, Endpoint, Message, Received};
use crate::deferred::Work;
use crate::device::{self, Device};
use crate::memory::{self, Pages, TablePages};
use crate::object::{self, Account, Capability, Object, Program};
use crate::process::{self, Launch, Process};
use crate::sync::{Mutex, Semaphore};
use crate::threads::{self, Handle};
use crate::{boot_data, boot_screen, console, entry, heap, isolation, panic, power, system, time};

#[path = "../../../userland/nova-test-program/src/behavior.rs"]
mod behavior;

use behavior::Behavior;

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

/// Prova che la chiavetta di `cargo nova usb` offre nel menu. Uguale a `computer`, ma l'esito resta sullo schermo: la
/// porta che chiude QEMU, in un computer vero, potrebbe appartenere a un dispositivo.
const REAL_COMPUTER: &str = "computer-vero";

/// Una prova del kernel, che va in panic se non riesce.
type Check = fn(&BootInfo<'_>);

/// Esegue la prova e chiude QEMU con il suo esito.
pub(crate) fn run(name: &str, info: &BootInfo<'_>) -> ! {
    if name == "schermo-blocco" {
        stop_on_screen();
    }
    if name == REAL_COMPUTER {
        check_computer(info);
        nova_hal::halt()
    }
    panic::exit_emulator_on_panic();
    match name {
        "avvio" => {}
        "dati" => {
            check_module(info);
            check_date(info);
            check_boot_screen(info);
        }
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
        "tempo" => check_time(),
        "spegnimento-diretto" => power::off(),
        "sospensione" => suspend::check(info),
        "thread" => check_threads(),
        "computer" => check_computer(info),
        // La seconda esiste solo su ARM64.
        "processori" | "virtualizzazione" => {
            let processors = nova_hal::online_processors();
            assert!(processors == 4, "processori attivi: {processors}");
            check_processors();
        }
        "topologia" => check_topology(),
        "processo" => check_processes(info),
        "isolamento" => check_isolation(info),
        "difese" => check_defenses(info, true, check_isolation),
        "difese-thread" => check_defenses(info, true, check_program_threads),
        "difese-messaggi" => check_defenses(info, true, check_messages),
        "difese-amd" => check_defenses(info, false, check_isolation),
        "difese-amd-thread" => check_defenses(info, false, check_program_threads),
        "difese-amd-messaggi" => check_defenses(info, false, check_messages),
        "costo" => measure_costs(info),
        "thread-programmi" => check_program_threads(info),
        "messaggi" => check_messages(info),
        "condivisa" => check_shared_memory(info),
        "servizi" => check_services(info),
        "quote" => check_quotas(info),
        "profili" => check_profiles(info),
        "dispositivi" => check_devices(info),
        "chiamate" => check_random_calls(info),
        "driver" => check_drivers(info),
        "disco" | "disco-nvme" => check_disks(info),
        "disco-sata" => check_sata(info),
        "rete" | "rete-intel" | "rete-intel-server" | "rete-realtek" => check_network(info),
        "audio" | "audio-hda" => check_sound(info),
        "audio-usb" => check_usb_sound(info),
        "schermo-avvio" => check_firmware_screen(info),
        "schermo" => check_screens(info),
        "input" => check_inputs(info),
        "ps2" => check_ps2(info),
        "sospensione-ps2" => {
            let result = crate::suspend::suspend();
            assert!(result.is_ok(), "computer non sospeso: {result:?}");
            check_ps2(info);
        }
        "usb" | "usb1" | "usb1-intel" => check_usb(info, Behavior::UseUsb),
        "chiavetta" | "chiavetta-usb2" | "chiavetta-usb1" | "chiavetta-usb1-intel" => {
            check_usb(info, Behavior::UseUsbDisks)
        }
        "dischi-esterni" => check_external_disks(info),
        "file" => check_files(info, Behavior::UseFiles),
        "std" => check_files(info, Behavior::UsePrograms),
        "shell" => check_files(info, Behavior::UseShell),
        "grafica" => check_files(info, Behavior::DrawInterface),
        "linux" => check_files(info, Behavior::RunLinux),
        "linux-dinamico" => check_files(info, Behavior::RunLinuxDynamic),
        "linux-rete" => check_linux_network(info),
        "linux-segnali" => check_files(info, Behavior::RunLinuxSignals),
        "linux-shell" => check_files(info, Behavior::RunLinuxShell),
        "linux-terminale" => check_files(info, Behavior::RunLinuxTerminal),
        "linux-thread" => check_files(info, Behavior::RunLinuxThreads),
        "volumi" | "settori-grandi" => check_volumes(info, Behavior::UseVolumes),
        "disco-cifrato" => check_volumes(info, Behavior::UseEncryptedVolume),
        "sistema" => check_system(info),
        "identita"
        | "finestre"
        | "interazione"
        | "interazione-usb"
        | "schede-a-caldo"
        | "schede-non-isolate"
        | "schede-ricordate"
        | "copie"
        | "riparazione-esterna"
        | "motore"
        | "motore-isolato"
        | "vpn"
        | "wifi"
        | "riservatezza"
        | "due-schermi"
        | "schermo-riserva"
        | "tempi-finestre"
        | "componenti"
        | "preferenze"
        | "scrivania"
        | "finestre-firmware"
        | "permessi"
        | "suoni-guasto"
        | "servizi-ritrovati"
        | "pacchetti"
        | "applicazioni"
        | "caratteri"
        | "scritture"
        | "kit"
        | "archivio"
        | "supporto"
        | "installazione-guidata"
        | "installazione-voce"
        | "installazione-cifrata"
        | "riparazione-guidata"
        | "riparazione-cifrata"
        | "supporto-usb"
        | "recupero"
        | "riparazione"
        | "installazione"
        | "installazione-nvme"
        | "installazione-sata"
        | "versione-nuova"
        | "avvio-protetto"
        | "versione-errata"
        | "versione-danneggiata"
        | "versione-fallita"
        | "aggiornamento"
        | "aggiornamento-rete"
        | "linux-pacchetti"
        | "linux-comandi"
        | "linux-audio"
        | "linux-strumenti"
        | "sistema-usb"
        | "sistema-usb2" => check_sessions(info),
        "spegnimento"
        | "launcher"
        | "ricerca"
        | "ricerca-documenti"
        | "impostazioni"
        | "impostazioni-rete"
        | "impostazioni-schede"
        | "impostazioni-vpn"
        | "impostazioni-wifi"
        | "impostazioni-aggiornamenti"
        | "impostazioni-ricerca"
        | "impostazioni-applicazioni"
        | "intelligenza"
        | "assistente"
        | "riordino"
        | "impostazioni-copie"
        | "impostazioni-suoni"
        | "scelta-file"
        | "suoni-scrivania"
        | "suoni-spenti"
        | "rustyfiles"
        | "monitor"
        | "consigli"
        | "schermata"
        | "memoria-piena"
        | "rustydisks"
        | "rustysecurity"
        | "rustysecurity-protetto"
        | "rustyphotos"
        | "rustystore"
        | "rustyvault"
        | "rustyvault-copia"
        | "shell-dal-vivo"
        | "scritture-scrivania"
        | "appunti-condivisi"
        | "cronologia-appunti"
        | "terminale"
        | "browser"
        | "browser-siti"
        | "browser-password"
        | "browser-veri"
        | "browser-video"
        | "browser-guasti"
        | "browser-cronologia"
        | "browser-nome-nascosto"
        | "browser-memoria"
        | "claude-code"
        | "wordcraft"
        | "gridcraft"
        | "deckcraft"
        | "pdfcraft"
        | "photocraft"
        | "vectorcraft"
        | "filmcraft"
        | "lightcraft"
        | "effectcraft"
        | "anicraft"
        | "designcraft"
        | "figcraft"
        | "texturecraft"
        | "materialcraft"
        | "soundcraft"
        | "cadcraft"
        | "stencilcraft"
        | "craft-anything"
        | "notepadrr"
        | "rscode"
        | "codium"
        | "codium-git"
        | "brave"
        | "terminale-strumenti"
        | "linux-finestre"
        | "trascinamento"
        | "primo-avvio"
        | "scorciatoie"
        | "fuso-orario"
        | "ora-di-rete"
        | "nomi-cifrati"
        | "ingrandimento"
        | "notifiche"
        | "controlli"
        | "gesti"
        | "disposizione"
        | "anteprime"
        | "dock"
        | "schermo-intero"
        | "desktop"
        | "accesso"
        | "lettore"
        | "voce"
        | "voce-naturale"
        | "voce-riserva"
        | "inattivita"
        | "sospensione-scrivania"
        | "sospensione-nvme"
        | "sospensione-sata"
        | "portatile"
        | "supporto-bios"
        | "recupero-bios"
        | "installazione-bios"
        | "portatile-bios" => {
            check_sessions(info);
            power::off()
        }
        "iommu-amd" => check_amd_boundary(info),
        "iommu" => {
            let [device, _] = generators();
            let before = isolation::rejected();
            check_boundary(info, &device);
            assert!(isolation::rejected() > before, "accesso non segnalato");
            check_devices(info);
        }
        "iommu-riservata" => {
            let [device, _] = generators();
            check_boundary(info, &device);
        }
        "liberata-altro" => read_page_freed_elsewhere(),
        _ => panic!("prova sconosciuta: {name}"),
    }
    println!("NOVA OS: prova completata");
    nova_hal::exit_emulator(Outcome::Success)
}

/// Le prove che non richiedono dispositivi simulati, una dopo l'altra: valgono su qualsiasi computer.
fn check_computer(info: &BootInfo<'_>) {
    let checks: [(&str, Check); 12] = [
        // Per prima: le altre lasciano pagine occupate qua e là, e un'immagine 4K ha bisogno di 32 MiB continui.
        ("condivisa", check_shared_memory),
        ("memoria", |_| check_memory()),
        ("tempo", |_| check_time()),
        ("thread", |_| check_threads()),
        ("processori", |_| check_processors()),
        ("processo", check_processes),
        ("isolamento", check_isolation),
        ("difese", |info| {
            check_defenses(info, nova_hal::has_separate_tables(), check_program_threads);
        }),
        ("messaggi", check_messages),
        ("servizi", check_services),
        ("quote", check_quotas),
        ("profili", check_profiles),
    ];
    let show = |title: &str, text: &str| {
        console::with_output(|| boot_screen::show_page(title, text));
    };
    let mut report = format!(
        "Processore: {}\nProcessori in uso: {}\nMemoria libera: {} MiB\n\n",
        nova_hal::cpu_info(),
        nova_hal::online_processors(),
        (memory::free_frames() as u64 * PAGE_SIZE) >> 20
    );
    for (index, (name, check)) in checks.iter().enumerate() {
        let title = format!("Prova {} di {}: {name}", index + 1, checks.len());
        println!("{title}");
        show(&title, &report);
        let start = time::now();
        check(info);
        let duration = (time::now() - start).as_millis();
        report.push_str(&format!("Riuscita: {name}, {duration} ms\n"));
    }
    show(
        "Prove riuscite. Fotografa questa schermata, poi spegni tenendo premuto il pulsante di accensione.",
        &report,
    );
    println!("{report}");
    println!("Prove del computer riuscite: {}", checks.len());
}

fn expect_exception(fault: Fault) {
    nova_hal::provoke(fault);
    panic!("il processore non ha segnalato l'errore: {fault:?}");
}

/// Il kernel si ferma davvero, come su un computer: lo schermo lo controlla `nova-dev`.
fn stop_on_screen() -> ! {
    println!("Messaggi sullo schermo");
    // Il tempo di guardarli.
    sleep(4000);
    panic!("motivo di prova");
}

fn check_module(info: &BootInfo<'_>) {
    assert!(
        module(info, "prova") == TEST_MODULE,
        "contenuto del modulo diverso da quello atteso"
    );
}

fn check_date(info: &BootInfo<'_>) {
    let Some((start, now)) = info.date().zip(time::date().map(Duration::from_nanos)) else {
        panic!("data assente");
    };
    let passed = now.checked_sub(start);
    assert!(
        passed.is_some_and(|passed| passed < Duration::from_secs(60)),
        "data errata: {passed:?}"
    );
    println!("Data provata");
}

fn check_boot_screen(info: &BootInfo<'_>) {
    let Ok(Some(screen)) = info.framebuffer() else {
        panic!("schermo assente");
    };
    match boot_screen::wrong_pixels(&screen) {
        Ok(0) => println!("Schermata di avvio verificata"),
        Ok(wrong) => panic!("pixel diversi da quelli attesi: {wrong}"),
        Err(error) => panic!("schermo non leggibile: {error:?}"),
    }
}

fn module(info: &BootInfo<'_>, name: &str) -> &'static [u8] {
    let mut modules = match info.modules() {
        Ok(modules) => modules,
        Err(error) => panic!("moduli non validi: {error:?}"),
    };
    match modules.find(|module| module.name == name) {
        Some(module) => boot_data::read(info, module.range),
        None => panic!("modulo assente: {name}"),
    }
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
    prepare_tables();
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

/// Le tabelle di pagina del kernel restano dopo il primo uso. Creandole qui per 4 MiB, le prove che
/// contano le pagine non dipendono da quanto spazio era già occupato.
fn prepare_tables() {
    drop(new_pages(1024));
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

fn check_time() {
    check_order();
    check_board_clock();
    if nova_hal::has_steady_cycles() {
        // La misura dura un secondo. Intanto l'orologio deve cambiare contatore senza salti.
        let end = time::now() + Duration::from_secs(5);
        while !time::uses_processor_counter() {
            check_order();
            assert!(time::now() < end, "contatore del processore non usato");
        }
        check_order();
        check_board_clock();
    }
    check_timers();
    check_disabled_interrupts();
}

fn check_order() {
    let mut last = time::now();
    for _ in 0..10_000 {
        let now = time::now();
        assert!(now >= last, "l'orologio è tornato indietro");
        last = now;
    }
}

/// Confronta l'orologio con quello della scheda madre, che ha una base dei tempi diversa.
fn check_board_clock() {
    let next_second = || {
        let start = nova_hal::board_seconds();
        while nova_hal::board_seconds() == start {}
        time::now()
    };
    // Una pausa della macchina ospite può falsare una misura, non tre di seguito.
    let mut elapsed = Duration::ZERO;
    let correct = (0..3).any(|_| {
        let start = next_second();
        elapsed = next_second() - start;
        elapsed.abs_diff(Duration::from_secs(1)) < Duration::from_millis(50)
    });
    assert!(correct, "un secondo misurato come {elapsed:?}");
    println!("Orologio provato");
}

static ORDER: Lock<Vec<usize>> = Lock::new(Vec::new());

fn record(value: usize) {
    // Alloca: i lavori rinviati devono poterlo fare, i gestori degli interrupt no.
    ORDER.lock().push(value);
}

fn check_timers() {
    let start_timer = |milliseconds, argument| {
        let work = Work {
            run: record,
            argument,
        };
        match time::after(Duration::from_millis(milliseconds), work) {
            Ok(id) => id,
            Err(error) => panic!("timer non avviato: {error:?}"),
        }
    };
    // Scadenze distanti: una pausa della macchina ospite non deve cambiarne l'ordine.
    const NEVER: u64 = 1_000_000;
    start_timer(300, 3);
    start_timer(100, 1);
    let cancelled = start_timer(NEVER, 9);
    start_timer(200, 2);
    assert!(time::cancel(cancelled), "timer non annullato");
    assert!(!time::cancel(cancelled), "timer annullato due volte");

    let before = time::interrupts();
    let start = time::now();
    sleep(400);
    let elapsed = time::now() - start;
    assert!(
        elapsed >= Duration::from_millis(400),
        "risveglio anticipato"
    );
    assert!(
        *ORDER.lock() == [1, 2, 3],
        "timer in ordine errato: {:?}",
        *ORDER.lock()
    );
    // Quattro scadenze, più qualche scatto anticipato: il processore deve dormire tra l'una e
    // l'altra, non essere risvegliato di continuo.
    let interrupts = time::interrupts() - before;
    assert!((1..50).contains(&interrupts), "interrupt: {interrupts}");

    ORDER.lock().clear();
    // Il kernel può occuparne uno, quello che mostra i messaggi se l'avvio non finisce.
    let available = time::MAX_TIMERS - 1;
    let timers: Vec<_> = (0..available)
        .map(|index| start_timer(NEVER, index))
        .collect();
    let extra = Work {
        run: record,
        argument: 0,
    };
    let last = time::after(Duration::from_millis(NEVER), extra);
    assert!(
        last.is_err() || time::after(Duration::ZERO, extra).is_err(),
        "limite dei timer ignorato"
    );
    assert!(timers.into_iter().chain(last).all(time::cancel));
    for index in 0..available {
        start_timer(5, index);
    }
    // `sleep` non è disponibile finché tutti i timer sono occupati.
    while ORDER.lock().len() < available {
        threads::yield_now();
    }
    assert!(ORDER.lock().iter().copied().eq(0..available));
    println!("Timer provati");
}

/// Un interrupt arrivato mentre un blocco è in uso resta in attesa e non va perso.
fn check_disabled_interrupts() {
    let data = Lock::new(());
    let guard = data.lock();
    let work = Work {
        run: record,
        argument: 100,
    };
    assert!(time::after(Duration::from_millis(1), work).is_ok());
    let before = time::interrupts();
    let start = time::now();
    while time::now() - start < Duration::from_millis(5) {}
    // Il conto comprende gli altri processori, che nel frattempo li gestiscono.
    assert!(
        nova_hal::online_processors() > 1 || time::interrupts() == before,
        "interrupt gestito mentre erano disabilitati"
    );
    drop(guard);
    // Se l'interrupt fosse andato perso, l'attesa non finirebbe e la prova scadrebbe.
    while ORDER.lock().last() != Some(&100) {
        threads::yield_now();
    }
    println!("Attesa degli interrupt provata");
}

fn sleep(milliseconds: u64) {
    if time::sleep(Duration::from_millis(milliseconds)).is_err() {
        panic!("nessun timer disponibile");
    }
}

/// Fa lavorare insieme tutti i processori su heap, pagine e dati protetti da un blocco.
fn check_processors() {
    const ROUNDS: usize = 300;
    static COUNTER: Lock<usize> = Lock::new(0);

    fn work(index: usize) {
        assert!(
            nova_hal::processor_index() == index,
            "thread eseguito dal processore sbagliato"
        );
        let value = index.to_le_bytes()[0] + 1;
        for round in 0..ROUNDS {
            let block = alloc::vec![value; 1 + round * 7];
            // La restituzione delle pagine coinvolge tutti gli altri processori.
            let mut pages = new_pages(1);
            pages.bytes_mut().fill(value);
            for _ in 0..20 {
                *COUNTER.lock() += 1;
            }
            assert!(
                block.iter().all(|byte| *byte == value)
                    && pages.bytes_mut().iter().all(|byte| *byte == value),
                "memoria condivisa per errore tra processori"
            );
        }
    }

    let processors = nova_hal::online_processors();
    let handles: Vec<_> = (0..processors)
        .map(|index| {
            spawn(Class::Interactive, Affinity::only(index), move || {
                work(index)
            })
        })
        .collect();
    handles.into_iter().for_each(Handle::join);
    assert!(
        *COUNTER.lock() == processors * ROUNDS * 20,
        "incrementi persi: {}",
        *COUNTER.lock()
    );
    println!("Processori provati: {processors}");
}

/// Otto processori in quattro core e due CPU: quattro thread devono avere un core ciascuno.
fn check_topology() {
    const PROCESSORS: usize = 8;
    const CORES: usize = 4;
    const ROUNDS: u64 = 20;
    /// Core su cui lavora ogni thread, uno per posto.
    static CORE: [AtomicU32; CORES] = [const { AtomicU32::new(u32::MAX) }; CORES];
    static STOP: AtomicBool = AtomicBool::new(false);

    let places: Vec<_> = (0..PROCESSORS).filter_map(threads::place).collect();
    let count = |value: fn(&Place) -> u32| {
        let mut values: Vec<_> = places.iter().map(value).collect();
        values.sort_unstable();
        values.dedup();
        values.len()
    };
    println!(
        "Topologia: {} processori, {} core, {} cache, {} nodi",
        places.len(),
        count(|place| place.core),
        count(|place| place.cache),
        count(|place| place.node)
    );

    const PAGES: u64 = 256;
    for (index, place) in places.iter().enumerate() {
        let node = place.node;
        spawn(Class::Interactive, Affinity::only(index), move || {
            let near = memory::count_near(&new_pages(PAGES));
            assert!(
                near as u64 == PAGES,
                "processore {index}, nodo {node}: {near} pagine vicine su {PAGES}"
            );
        })
        .join();
    }
    // Quando un nodo è pieno le pagine arrivano dall'altro. Le risorse dell'ultimo thread si recuperano poco dopo la sua
    // fine, forse durante la prova: una pagina persa manca invece sempre.
    let is_whole = (0..20).any(|_| {
        let free = memory::free_frames();
        let found = memory::check_every_frame();
        let is_whole = found == Ok(free);
        if !is_whole {
            println!("Pagine libere {free}, trovate {found:?}");
            sleep(20);
        }
        is_whole
    });
    assert!(is_whole, "pagine perse");
    println!("Memoria vicina a ogni processore");

    let handles: Vec<_> = CORE
        .iter()
        .map(|core| {
            spawn(Class::Interactive, Affinity::ANY, move || {
                while !STOP.load(Ordering::Relaxed) {
                    if let Some(place) = threads::place(nova_hal::processor_index()) {
                        core.store(place.core, Ordering::Relaxed);
                    }
                    core::hint::spin_loop();
                }
            })
        })
        .collect();
    // Il tempo di distribuirsi. Poi un altro thread può comunque spostarne uno per un turno.
    sleep(200);
    let separate = (0..ROUNDS)
        .filter(|_| {
            sleep(10);
            let mut cores = CORE.each_ref().map(|core| core.load(Ordering::Relaxed));
            cores.sort_unstable();
            cores.windows(2).all(|pair| pair[0] != pair[1])
        })
        .count();
    STOP.store(true, Ordering::Relaxed);
    handles.into_iter().for_each(Handle::join);
    assert!(
        separate as u64 * 4 >= ROUNDS * 3,
        "thread sullo stesso core: separati {separate} volte su {ROUNDS}"
    );
    println!("Un core per ogni thread");
}

/// Un processore legge una pagina, un altro la libera: il primo non deve più raggiungerla.
fn read_page_freed_elsewhere() {
    static STEP: AtomicUsize = AtomicUsize::new(0);
    fn read_twice(address: usize) {
        read(address as u64);
        STEP.store(1, Ordering::Release);
        while STEP.load(Ordering::Acquire) != 2 {
            core::hint::spin_loop();
        }
        println!("Lettura dal processore {}", nova_hal::processor_index());
        read(address as u64);
        panic!("la pagina liberata è ancora accessibile da un altro processore");
    }

    // Con le attese attive ogni thread resta sul proprio processore.
    let address = {
        let pages = new_pages(1);
        let address = pages.start() as usize;
        spawn(Class::Interactive, Affinity::only(1), move || {
            read_twice(address);
        });
        let owner = spawn(Class::Interactive, Affinity::only(0), move || {
            while STEP.load(Ordering::Acquire) != 1 {
                core::hint::spin_loop();
            }
            drop(pages);
            STEP.store(2, Ordering::Release);
        });
        owner.join();
        address
    };
    sleep(5000);
    panic!("nessun errore per la lettura all'indirizzo {address:#x}");
}

fn spawn(class: Class, affinity: Affinity, work: impl FnOnce() + Send + 'static) -> Handle {
    match threads::spawn(class, affinity, work) {
        Ok(handle) => handle,
        Err(error) => panic!("thread non avviato: {error:?}"),
    }
}

fn check_threads() {
    check_thread_limits();
    check_waiting();
    check_shares();
}

/// Migliaia di thread brevi: stack e posti devono tornare disponibili.
fn check_thread_limits() {
    let settled = || {
        // Le risorse dell'ultimo thread si recuperano poco dopo la sua fine.
        sleep(20);
        memory::free_frames()
    };
    spawn(Class::Interactive, Affinity::ANY, || {}).join();
    let before = settled();
    let ended = Arc::new(AtomicUsize::new(0));
    for _ in 0..50 {
        let handles: Vec<_> = (0..40)
            .map(|_| {
                let ended = Arc::clone(&ended);
                spawn(Class::Interactive, Affinity::ANY, move || {
                    threads::yield_now();
                    ended.fetch_add(1, Ordering::Relaxed);
                })
            })
            .collect();
        handles.into_iter().for_each(Handle::join);
    }
    assert!(ended.load(Ordering::Relaxed) == 2000, "thread persi");
    let mut after = settled();
    let started = time::now();
    // Con pochi processori liberi il recupero può richiedere più tempo: le pagine perse davvero non tornano mai.
    while before.saturating_sub(after) >= 200 && time::now() - started < Duration::from_secs(5) {
        after = settled();
    }
    // Lo heap può essere cresciuto, gli stack no.
    assert!(
        before.saturating_sub(after) < 200,
        "pagine perse: {}",
        before.saturating_sub(after)
    );
    assert!(
        threads::spawn(Class::Interactive, Affinity::only(63), || {}).is_err(),
        "accettato un processore assente"
    );
    println!("Thread provati: 2000");
}

fn check_waiting() {
    // Produttori e consumatori con una coda di due posti.
    const ITEMS: usize = 500;
    struct Channel {
        items: Mutex<Vec<usize>>,
        free: Semaphore,
        ready: Semaphore,
    }
    let channel = Arc::new(Channel {
        items: Mutex::new(Vec::new()),
        free: Semaphore::new(2),
        ready: Semaphore::new(0),
    });
    let sum = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for _ in 0..3 {
        let producer = Arc::clone(&channel);
        handles.push(spawn(Class::Interactive, Affinity::ANY, move || {
            for item in 1..=ITEMS {
                producer.free.acquire();
                producer.items.lock().push(item);
                producer.ready.release();
            }
        }));
        let consumer = Arc::clone(&channel);
        let sum = Arc::clone(&sum);
        handles.push(spawn(Class::Background, Affinity::ANY, move || {
            for _ in 0..ITEMS {
                consumer.ready.acquire();
                let item = consumer.items.lock().pop();
                consumer.free.release();
                sum.fetch_add(item.unwrap_or(0), Ordering::Relaxed);
            }
        }));
    }
    handles.into_iter().for_each(Handle::join);
    assert!(
        sum.load(Ordering::Relaxed) == 3 * ITEMS * (ITEMS + 1) / 2,
        "elementi persi o ripetuti"
    );

    // Un permesso che non arriva: l'attesa finisce e non lascia tracce.
    let empty = Semaphore::new(0);
    let start = time::now();
    assert!(!empty.acquire_timeout(Duration::from_millis(30)));
    assert!(time::now() - start >= Duration::from_millis(30));
    empty.release();
    assert!(empty.acquire_timeout(Duration::from_millis(30)));

    // Un'attesa lunga su un blocco non impedisce agli altri di lavorare.
    let slow = Arc::new(Mutex::new(0));
    let holder = Arc::clone(&slow);
    let started = Arc::new(Semaphore::new(0));
    let signal = Arc::clone(&started);
    let handle = spawn(Class::Interactive, Affinity::ANY, move || {
        let mut value = holder.lock();
        signal.release();
        sleep(30);
        *value = 1;
    });
    started.acquire();
    assert!(*slow.lock() == 1, "blocco preso da due thread");
    handle.join();
    println!("Attese provate");
}

/// Thread sempre attivi sullo stesso processore: il tempo segue le classi e nessuno resta fermo.
fn check_shares() {
    static STOP: AtomicUsize = AtomicUsize::new(0);
    fn spin() {
        while STOP.load(Ordering::Relaxed) == 0 {
            core::hint::spin_loop();
        }
    }
    let last = nova_hal::online_processors() - 1;
    let start = |class| spawn(class, Affinity::only(last), spin);
    let threads = [
        start(Class::Interactive),
        start(Class::Interactive),
        start(Class::Background),
        start(Class::Idle),
        start(Class::Realtime),
    ];
    sleep(3000);
    let used = threads
        .each_ref()
        .map(|handle| threads::used(handle.id()).unwrap_or(0) / 1_000_000);
    STOP.store(1, Ordering::Relaxed);
    threads.into_iter().for_each(Handle::join);

    let [first, second, background, idle, realtime] = used;
    println!("Millisecondi usati: {used:?}");
    assert!(first.abs_diff(second) <= 20, "thread uguali, tempi diversi");
    assert!(
        (4..=16).contains(&(first / background.max(1))),
        "tempo di Background fuori proporzione"
    );
    assert!(idle > 0, "thread Idle mai eseguito");
    let total: u64 = used.iter().sum();
    assert!(
        (70..=90).contains(&(realtime * 100 / total)),
        "limite delle classi prioritarie ignorato"
    );
    println!("Suddivisione del tempo provata");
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

/// Pagine a disposizione di ogni processo di prova.
const PROCESS_PAGES: usize = 384;
/// Pagine di un'immagine 4K con quattro byte per punto.
const IMAGE_PAGES: usize = 3840 * 2160 * 4 / PAGE_SIZE as usize;

/// Processo di prova da avviare.
struct Setup<'a> {
    file: &'a [u8],
    behavior: Behavior,
    argument: u64,
    capability: Option<Capability>,
    pages: usize,
    class: Class,
    is_supervisor: bool,
    limits: Option<Limits>,
    can_place: bool,
}

impl<'a> Setup<'a> {
    fn new(file: &'a [u8], behavior: Behavior, argument: u64) -> Self {
        Self {
            file,
            behavior,
            argument,
            capability: None,
            pages: PROCESS_PAGES,
            class: Class::Interactive,
            is_supervisor: false,
            limits: None,
            can_place: false,
        }
    }

    fn try_start(self) -> Option<Arc<Process>> {
        let program = nova_elf::Program::parse(self.file).ok()?;
        let image = process::load(&program, 0, self.can_place, Budget::new(self.pages)).ok()?;
        let launch = Launch {
            arguments: [self.behavior as u64, self.argument],
            capability: self.capability,
            max_threads: PROCESS_THREADS,
            class: self.class,
            is_supervisor: self.is_supervisor,
            limits: self.limits,
            charge: Account::new().charge()?,
            parent: None,
        };
        process::launch(image, launch).ok()
    }

    fn start(self) -> Arc<Process> {
        let behavior = self.behavior;
        match self.try_start() {
            Some(process) => process,
            None => panic!("processo non avviato: {behavior:?}"),
        }
    }
}

fn start(program: &[u8], behavior: Behavior, argument: u64) -> Arc<Process> {
    Setup::new(program, behavior, argument).start()
}

/// Attende che la memoria libera torni al valore indicato.
fn expect_free_frames(expected: usize) {
    for _ in 0..200 {
        if memory::free_frames() == expected {
            return;
        }
        sleep(5);
    }
    panic!(
        "pagine libere: {}, attese {expected}",
        memory::free_frames()
    );
}

/// Memoria libera a riposo, dopo che le strutture riutilizzate hanno raggiunto la dimensione finale.
fn settled_free_frames(program: &[u8]) -> usize {
    prepare_tables();
    let handles: Vec<_> = (0..20)
        .map(|_| start(program, Behavior::Normal, 0))
        .collect();
    handles.into_iter().for_each(|handle| {
        handle.wait();
    });
    sleep(200);
    memory::free_frames()
}

fn check_processes(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    assert!(
        Setup::new(&program[..100], Behavior::Normal, 0)
            .try_start()
            .is_none(),
        "programma troncato accettato"
    );
    let free = settled_free_frames(program);

    let mut ended = 0;
    for round in 0..10 {
        let codes: Vec<u32> = (0..20).map(|index| round * 100 + index).collect();
        let handles: Vec<_> = codes
            .iter()
            .map(|code| start(program, Behavior::Normal, (*code).into()))
            .collect();
        for (handle, code) in handles.into_iter().zip(codes) {
            assert!(
                handle.wait() == ProgramOutcome::Exited(code),
                "esito diverso da {code}"
            );
            ended += 1;
        }
    }
    // Con poche pagine l'avvio fallisce a metà: anche quelle devono tornare.
    for limit in 0..40 {
        let setup = Setup {
            pages: limit,
            ..Setup::new(program, Behavior::Normal, 0)
        };
        if let Some(handle) = setup.try_start() {
            handle.wait();
        }
    }
    expect_free_frames(free);
    println!("Processi provati: {ended}");

    // Più programmi che processori, nessuno dei quali termina da solo.
    let handles: Vec<_> = [Behavior::Spin, Behavior::CallForever, Behavior::Wait]
        .into_iter()
        .cycle()
        .take(18)
        .map(|behavior| start(program, behavior, 0))
        .collect();
    sleep(50);
    for handle in handles {
        handle.kill();
        assert!(
            handle.wait() == ProgramOutcome::Stopped,
            "processo non fermato"
        );
    }
    // Fermato prima ancora di partire.
    for _ in 0..20 {
        let handle = start(program, Behavior::Spin, 0);
        handle.kill();
        assert!(
            handle.wait() == ProgramOutcome::Stopped,
            "processo non fermato"
        );
    }
    expect_free_frames(free);
    println!("Fine forzata provata");
}

/// Numeri degli errori di un programma, definiti dal processore.
#[cfg(target_arch = "x86_64")]
mod error {
    use super::Behavior;

    /// Istruzione non valida.
    pub(super) const INVALID: u8 = 6;
    const PRIVILEGED: u8 = 13;
    /// Memoria assente o vietata: letta o scritta, ed eseguita.
    pub(super) const MEMORY: u8 = 14;
    pub(super) const EXECUTION: u8 = 14;
    pub(super) const ANY: u8 = u8::MAX;

    pub(super) const INSTRUCTIONS: [(Behavior, u8); 12] = [
        (Behavior::Halt, PRIVILEGED),
        (Behavior::DisableInterrupts, PRIVILEGED),
        (Behavior::ReadPort, PRIVILEGED),
        (Behavior::ReadControlRegister, PRIVILEGED),
        (Behavior::ReadModelRegister, PRIVILEGED),
        (Behavior::FastCall, INVALID),
        (Behavior::RaiseTimer, PRIVILEGED),
        (Behavior::RaiseDoubleFault, PRIVILEGED),
        (Behavior::Breakpoint, PRIVILEGED),
        (Behavior::SingleStep, 1),
        (Behavior::CalculationError, 16),
        (Behavior::ExtendedRegisters, INVALID),
    ];
}

/// Come sopra, per ARM64.
#[cfg(target_arch = "aarch64")]
mod error {
    use super::Behavior;

    pub(super) const INVALID: u8 = 0x00;
    const REGISTER: u8 = 0x18;
    pub(super) const MEMORY: u8 = 0x24;
    pub(super) const EXECUTION: u8 = 0x20;
    pub(super) const ANY: u8 = u8::MAX;

    pub(super) const INSTRUCTIONS: [(Behavior, u8); 11] = [
        (Behavior::Halt, 0x01),
        (Behavior::DisableInterrupts, REGISTER),
        (Behavior::ReadPort, REGISTER),
        (Behavior::ReadControlRegister, INVALID),
        (Behavior::ReadModelRegister, REGISTER),
        (Behavior::FastCall, 0x15),
        (Behavior::RaiseTimer, REGISTER),
        (Behavior::RaiseDoubleFault, INVALID),
        (Behavior::Breakpoint, 0x3c),
        (Behavior::SingleStep, INVALID),
        // Un processore con SVE la riconosce e la vieta, uno senza la trova non valida.
        (Behavior::ExtendedRegisters, ANY),
    ];
}

fn check_isolation(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    let free = settled_free_frames(program);

    static KERNEL_VALUE: AtomicUsize = AtomicUsize::new(0);
    let kernel_code = check_isolation as *const () as u64;
    let kernel_data = (&raw const KERNEL_VALUE).addr() as u64;
    let direct_map = info.direct_map_offset();

    for (behavior, argument) in [
        (Behavior::Registers, 0),
        (Behavior::BadArguments, kernel_code),
        (Behavior::BadArguments, kernel_data & !(PAGE_SIZE - 1)),
        (Behavior::BadArguments, direct_map),
        (Behavior::MemoryLimit, 0),
        (Behavior::ChangeFlags, 0),
    ] {
        let outcome = start(program, behavior, argument).wait();
        assert!(
            outcome == ProgramOutcome::Exited(0),
            "{behavior:?} ({argument:#x}): {outcome:?}"
        );
    }
    println!("Chiamate provate");

    // Resta attivo durante tutte le altre prove, che non devono danneggiarlo.
    let victim = start(program, Behavior::Wait, 0);
    let private = loop {
        if let Some((address, 0x5a)) = victim.first_mapped_byte() {
            break address;
        }
        sleep(1);
    };
    for (behavior, argument, error) in [
        (Behavior::ReadAddress, private, error::MEMORY),
        (Behavior::WriteAddress, private, error::MEMORY),
        (Behavior::ReadAddress, kernel_code, error::MEMORY),
        (Behavior::ReadAddress, kernel_data, error::MEMORY),
        (Behavior::ReadAddress, direct_map, error::MEMORY),
        (Behavior::WriteAddress, direct_map, error::MEMORY),
        (Behavior::ExecuteAddress, kernel_code, error::EXECUTION),
        (Behavior::ReadAddress, 0, error::MEMORY),
        // I processori x86-64 segnalano #GP; QEMU 8.2 senza KVM, per un suo errore, #PF.
        (Behavior::ReadAddress, 1 << 47, error::ANY),
        (Behavior::WriteCode, 0, error::MEMORY),
        (Behavior::WriteConstant, 0, error::MEMORY),
        (Behavior::ExecuteStack, 0, error::EXECUTION),
        (Behavior::ExecuteMapped, 0, error::EXECUTION),
        (Behavior::ReadUnmapped, 0, error::MEMORY),
        (Behavior::OverflowStack, 0, error::MEMORY),
        (Behavior::LeaveUserMemory, 0, error::ANY),
    ]
    .into_iter()
    .chain(error::INSTRUCTIONS.map(|(behavior, error)| (behavior, 0, error)))
    {
        let outcome = start(program, behavior, argument).wait();
        assert!(
            error == error::ANY && matches!(outcome, ProgramOutcome::Failed(_))
                || outcome == ProgramOutcome::Failed(error),
            "{behavior:?} ({argument:#x}): {outcome:?}, atteso {error:#x}"
        );
    }
    let outcome = start(program, Behavior::WideRegisters, 0).wait();
    let is_stopped = outcome == ProgramOutcome::Failed(error::INVALID);
    assert!(
        is_stopped != nova_hal::has_wide_vectors(),
        "registri vettoriali estesi: {outcome:?}"
    );
    let outcome = start(program, Behavior::Panic, 0).wait();
    assert!(outcome == ProgramOutcome::Exited(101), "Panic: {outcome:?}");

    assert!(
        victim.first_mapped_byte() == Some((private, 0x5a)),
        "memoria di un altro processo alterata"
    );
    victim.kill();
    victim.wait();
    // Più programmi che processori, due volte: i secondi non devono trovare i valori dei primi.
    for round in 0..2 {
        let count = 3 * nova_hal::online_processors() as u64;
        let programs: Vec<_> = (0..count)
            .map(|index| start(program, Behavior::KeepVectors, round * count + index + 1))
            .collect();
        for process in programs {
            expect_success(&process, "registri vettoriali");
        }
    }
    println!("Registri vettoriali provati");
    expect_free_frames(free);
    println!("Isolamento provato");
}

/// Controlla che le difese siano attive con un processore esposto, poi ripete `check`. Che resistano a
/// un attacco vero si può provare solo su un processore reale.
fn check_defenses(info: &BootInfo<'_>, separate: bool, check: fn(&BootInfo<'_>)) {
    assert!(
        nova_hal::has_separate_tables() == separate,
        "tabelle separate: scelta inattesa"
    );
    if separate {
        check_separate_tables(info);
    }
    check_speculation_control();
    check(info);
    println!("Difese provate");
}

/// Nelle tabelle di un programma del kernel deve restare solo ciò che serve a entrarvi.
fn check_separate_tables(info: &BootInfo<'_>) {
    let mut expected: Vec<_> = entry::entry_code()
        .step_by(PAGE_SIZE as usize)
        .map(|page| (page, Access::READ_EXECUTE))
        .chain(nova_hal::entry_pages())
        .collect();
    expected.sort_by_key(|(address, _)| *address);
    let pages = if cfg!(target_arch = "aarch64") {
        // Le radici delle tabelle, uguali per tutti i processori.
        1
    } else {
        // Una pagina per ogni processore, più la tabella delle eccezioni.
        nova_hal::online_processors() + 1
    };
    assert!(nova_hal::entry_pages().count() == pages);

    let process = start(module(info, "programma"), Behavior::Wait, 0);
    let pages = process.kernel_pages();
    process.kill();
    process.wait();
    assert!(
        pages == expected,
        "pagine del kernel in un programma: {pages:x?}, attese {expected:x?}"
    );
    println!("Pagine del kernel nei programmi: {}", pages.len());

    // Quelle pagine potrebbero essere lette da altri: i registri di un programma non devono restarvi.
    const SECRET: u64 = 0xa5c3_96f0_1e2d_7b48;
    let process = start(module(info, "programma"), Behavior::HoldRegisters, SECRET);
    sleep(100);
    process.kill();
    process.wait();
    for (page, _) in pages {
        for address in (page..page + PAGE_SIZE).step_by(size_of::<u64>()) {
            // SAFETY: le pagine appartengono al kernel e restano mappate per sempre. Un altro
            // processore può modificarle, perciò la lettura è volatile.
            let value = unsafe { (address as *const u64).read_volatile() };
            assert!(
                value != SECRET,
                "registro di un programma rimasto a {address:#x}"
            );
        }
    }
    println!("Registri dei programmi cancellati");
}

/// Ogni processore deve avere nel proprio registro il valore scelto. L'emulazione di QEMU ignora le
/// scritture: allora si può solo segnalarlo.
fn check_speculation_control() {
    if cfg!(target_arch = "aarch64") {
        // Le difese non dipendono da un registro.
        return;
    }
    let ignored = Arc::new(AtomicUsize::new(0));
    let processors = nova_hal::online_processors();
    for index in 0..processors {
        let ignored = Arc::clone(&ignored);
        spawn(
            Class::Interactive,
            Affinity(1 << index),
            move || match nova_hal::speculation_control() {
                Some((_, 0)) => {
                    ignored.fetch_add(1, Ordering::Relaxed);
                }
                Some((expected, value)) => {
                    assert!(
                        value == expected,
                        "registro: {value:#x}, atteso {expected:#x}"
                    );
                }
                None => {}
            },
        )
        .join();
    }
    match ignored.load(Ordering::Relaxed) {
        0 => println!("Registro di controllo provato"),
        count if count == processors => println!("Registro di controllo non simulato"),
        count => panic!("registro di controllo assente in {count} processori"),
    }
}

/// Misura chiamate e messaggi, su cui pesano le difese. Conta solo con un processore reale: in
/// emulazione i tempi dipendono da QEMU.
fn measure_costs(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    for _ in 0..3 {
        expect_success(&start(program, Behavior::MeasureCalls, 0), "chiamate");
        let (service, client) = start_connected(
            program,
            [(Behavior::Serve, 0), (Behavior::MeasureMessages, 0)],
        );
        expect_success(&client, "messaggi");
        expect_success(&service, "servizio");
    }
}

fn endpoints() -> [Arc<Endpoint>; 2] {
    match Account::new().charge().and_then(Endpoint::pair) {
        Some(pair) => pair,
        None => panic!("canale non creato"),
    }
}

/// Capability con tutti i diritti previsti per l'oggetto.
fn capability(object: Object) -> Capability {
    let rights = object.initial_rights();
    Capability::new(object, rights)
}

/// Avvia due processi collegati da un canale.
fn start_connected(
    program: &[u8],
    behaviors: [(Behavior, u64); 2],
) -> (Arc<Process>, Arc<Process>) {
    let [first, second] = endpoints().map(|endpoint| capability(Object::Endpoint(endpoint)));
    let start = |(behavior, argument), capability| {
        Setup {
            capability: Some(capability),
            ..Setup::new(program, behavior, argument)
        }
        .start()
    };
    (start(behaviors[0], first), start(behaviors[1], second))
}

/// Processi con più thread, che terminano in tutti i modi possibili.
fn check_program_threads(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    let free = settled_free_frames(program);
    // Le pagine bastano a 32 thread, contando gli stack che il kernel usa per loro.
    let start = |behavior, argument| {
        Setup {
            pages: 6 * PROCESS_PAGES,
            ..Setup::new(program, behavior, argument)
        }
        .start()
    };
    let started = time::now();
    for _ in 0..2 {
        expect_success(&start(Behavior::UseThreads, 0), "thread di un programma");
    }
    expect_no_objects();
    // I tempi distinguono una macchina lenta da un'attesa senza fine.
    let elapsed = |since: Duration| (time::now() - since).as_millis();
    println!("Thread di un programma provati ({} ms)", elapsed(started));

    const NOTHING: u64 = 99;
    for round in 0..5 {
        let started = time::now();
        let processes = [0, 1, 2, 3, 4, 5, NOTHING]
            .map(|manner| (manner, start(Behavior::EndWithThreads, manner)));
        for (manner, process) in processes {
            if manner == NOTHING {
                sleep(3 * round);
                process.kill();
            }
            let outcome = process.wait();
            let is_expected = match manner {
                0 => outcome == ProgramOutcome::Exited(7),
                4 => outcome == ProgramOutcome::Exited(0),
                NOTHING => outcome == ProgramOutcome::Stopped,
                _ => outcome == ProgramOutcome::Failed(error::MEMORY),
            };
            assert!(is_expected, "fine {manner}: {outcome:?}");
        }
        println!("Giro {round} concluso in {} ms", elapsed(started));
    }
    expect_no_objects();
    expect_free_frames(free);
    println!("Fine di programmi con più thread provata");
}

fn expect_success(process: &Process, name: &str) {
    let outcome = process.wait();
    assert!(outcome == ProgramOutcome::Exited(0), "{name}: {outcome:?}");
}

/// Attende che nessun oggetto o messaggio resti in memoria.
fn expect_no_objects() {
    // L'evento degli alloggiamenti serve finché il computer è acceso.
    let own = usize::from(device::has_slots());
    for _ in 0..200 {
        if object::live_objects() == own + device::lost_objects() && channel::queued_bytes() == 0 {
            return;
        }
        sleep(5);
    }
    panic!(
        "oggetti rimasti: {}, byte in coda: {}",
        object::live_objects(),
        channel::queued_bytes()
    );
}

fn check_messages(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    for (behavior, name) in [
        (Behavior::Handles, "handle"),
        (Behavior::Channels, "canali"),
        (Behavior::Pipes, "flussi"),
        (Behavior::Queues, "code"),
        (Behavior::Confined, "recinto"),
        (Behavior::LeaveObjects, "oggetti lasciati"),
    ] {
        // Ogni pacchetto di una coda conta almeno una pagina a chi lo invia.
        let setup = Setup {
            pages: 4 * PROCESS_PAGES,
            ..Setup::new(program, behavior, 0)
        };
        expect_success(&setup.start(), name);
        expect_no_objects();
    }
    println!("Handle e canali provati");

    const REQUESTS: u64 = 200;
    let pairs: Vec<_> = (0..6)
        .map(|_| {
            start_connected(
                program,
                [(Behavior::Serve, 0), (Behavior::Request, REQUESTS)],
            )
        })
        .collect();
    for (service, client) in &pairs {
        expect_success(client, "client");
        expect_success(service, "servizio");
    }
    println!("Richieste provate: {}", pairs.len() as u64 * REQUESTS);
    drop(pairs);
    expect_no_objects();

    // Un servizio che non legge rallenta solo chi gli scrive.
    let (service, client) = start_connected(
        program,
        [(Behavior::Wait, 0), (Behavior::RequestUnanswered, 0)],
    );
    expect_success(&client, "servizio lento");
    service.kill();
    service.wait();
    drop((service, client));

    // Un servizio che si interrompe, per errore o a forza, libera chi lo attende.
    for behavior in [Behavior::Panic, Behavior::Halt, Behavior::Spin] {
        let (service, client) =
            start_connected(program, [(behavior, 0), (Behavior::RequestAbandoned, 0)]);
        sleep(10);
        service.kill();
        expect_success(&client, "servizio interrotto");
    }
    // Un processo fermato mentre attende un messaggio.
    let (service, client) = start_connected(program, [(Behavior::Serve, 0), (Behavior::Wait, 0)]);
    sleep(10);
    service.kill();
    assert!(
        service.wait() == ProgramOutcome::Stopped,
        "servizio in attesa non fermato"
    );
    client.kill();
    client.wait();
    drop((service, client));
    expect_no_objects();
    println!("Servizi interrotti provati");
}

fn check_shared_memory(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    let free = settled_free_frames(program);
    for _ in 0..20 {
        let pairs: Vec<_> = (0..3)
            .map(|_| {
                start_connected(
                    program,
                    [(Behavior::ShareMemory, 0), (Behavior::UseShared, 0)],
                )
            })
            .collect();
        for (first, second) in pairs {
            expect_success(&first, "memoria creata");
            expect_success(&second, "memoria ricevuta");
        }
    }
    println!("Memoria condivisa provata");
    for _ in 0..2 {
        let [first, second] = endpoints().map(|endpoint| capability(Object::Endpoint(endpoint)));
        let share = Setup {
            capability: Some(first),
            pages: PROCESS_PAGES + IMAGE_PAGES,
            ..Setup::new(program, Behavior::ShareImage, 0)
        };
        // Chi riceve l'immagine non paga le sue pagine.
        let receive = Setup {
            capability: Some(second),
            ..Setup::new(program, Behavior::ReceiveImage, 0)
        };
        let (share, receive) = (share.start(), receive.start());
        expect_success(&share, "immagine creata");
        expect_success(&receive, "immagine ricevuta");
    }
    println!("Immagine 4K condivisa");
    for fault in [0, 1] {
        let outcome = start(program, Behavior::MisuseShared, fault).wait();
        assert!(
            outcome == ProgramOutcome::Failed(error::MEMORY),
            "uso vietato {fault}: {outcome:?}"
        );
    }
    expect_no_objects();
    expect_free_frames(free);
    println!("Usi vietati provati");
}

fn send_program(channel: &Endpoint, program: &Arc<Program>, kind: u32, data: &[u8]) {
    send(channel, kind, data, [Object::Program(Arc::clone(program))]);
}

/// Invia un messaggio dal kernel, che non attende: la coda deve avere posto.
fn send<const N: usize>(channel: &Endpoint, kind: u32, data: &[u8], objects: [Object; N]) {
    assert!(channel.has_room() == Ok(true), "coda piena o chiusa");
    let Some(mut message) = Message::new(0, 0, kind, data.len()) else {
        panic!("memoria dei messaggi esaurita");
    };
    message.data_mut().copy_from_slice(data);
    message.capabilities.extend(objects.map(capability));
    if let Err((error, _)) = channel.send(message) {
        panic!("messaggio non inviato: {error:?}");
    }
}

fn check_services(info: &BootInfo<'_>) {
    let file = module(info, "programma");
    let program = Program::from_boot(file);
    // Prima della misura, perché lo heap del kernel cresce e non si riduce.
    let manager = Program::from_boot(module(info, "servizi"));
    let free = settled_free_frames(file);
    // Comprende le pagine per i processi avviati da altri processi.
    let pages = 6 * PROCESS_PAGES;

    let [near, far] = endpoints();
    let parent = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages,
        is_supervisor: true,
        ..Setup::new(file, Behavior::StartPrograms, 0)
    }
    .start();
    send_program(&near, &program, 0, &[]);
    expect_success(&parent, "avvio da un programma");
    drop((near, parent));
    expect_no_objects();
    expect_free_frames(free);
    println!("Avvio da un programma provato");

    let [near, far] = endpoints();
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 24 * PROCESS_PAGES,
        ..Setup::new(file, Behavior::ManageServices, 0)
    }
    .start();
    send(&near, 0, &[], [manager, program].map(Object::Program));
    expect_success(&test, "gestore dei servizi");
    drop((near, test));
    expect_no_objects();
    expect_free_frames(free);
    println!("Gestore dei servizi provato");
}

/// Limiti di thread e di tempo dei gruppi di processi. Serve più di un processore.
fn check_quotas(info: &BootInfo<'_>) {
    let file = module(info, "programma");
    // Prima della misura, perché lo heap del kernel cresce e non si riduce.
    let program = Program::from_boot(file);
    let free = settled_free_frames(file);
    check_time_limit(file);
    println!("Limite di tempo provato");
    check_group_shares(file);
    println!("Tempo diviso tra i gruppi");
    check_group_threads(file, &program);
    println!("Limite di thread provato");
    expect_no_objects();
    expect_free_frames(free);
}

const UNLIMITED: Limits = Limits {
    threads: usize::MAX,
    time: None,
};

/// Processo con i thread indicati sempre attivi, in un gruppo proprio.
fn spin(file: &[u8], threads: u64, class: Class, limits: Limits) -> Arc<Process> {
    Setup {
        class,
        limits: Some(limits),
        pages: 4 * PROCESS_PAGES,
        ..Setup::new(file, Behavior::SpinThreads, threads)
    }
    .start()
}

fn end(process: &Process) {
    process.kill();
    process.wait();
}

/// Un quarto di processore in tutto, anche se ce ne sono altri liberi.
fn check_time_limit(file: &[u8]) {
    let limits = Limits {
        time: Some(WINDOW / 4),
        ..UNLIMITED
    };
    let process = spin(file, 4, Class::Interactive, limits);
    sleep(100);
    let (used, start) = (process.processor_time(), time::now());
    sleep(2000);
    let used = process.processor_time() - used;
    let share = used * 1000 / (time::now() - start).as_nanos() as u64;
    println!("Millesimi di processore usati: {share}, limite 250");
    assert!(
        (200..=270).contains(&share),
        "limite di tempo non rispettato"
    );
    end(&process);
}

/// Un programma non ottiene più tempo avviando più thread.
fn check_group_shares(file: &[u8]) {
    let mut processes = Vec::new();
    processes.push(spin(file, 12, Class::Interactive, UNLIMITED));
    for _ in 0..nova_hal::online_processors() {
        processes.push(spin(file, 1, Class::Interactive, UNLIMITED));
    }
    processes.push(spin(file, 1, Class::Idle, UNLIMITED));
    sleep(100);
    let times = || -> Vec<u64> {
        let times = processes.iter().map(|process| process.processor_time());
        times.map(|time| time / 1_000_000).collect()
    };
    let before = times();
    sleep(3000);
    let used: Vec<_> = times().iter().zip(before).map(|(a, b)| a - b).collect();
    println!("Millisecondi usati, il primo con 12 thread, l'ultimo Idle: {used:?}");
    let [first, ordinary @ .., idle] = &used[..] else {
        panic!("processi assenti");
    };
    for time in ordinary {
        assert!(
            first.abs_diff(*time) * 4 < *time,
            "tempo diviso per thread e non per gruppo"
        );
    }
    assert!(idle * 10 < *first, "processo Idle troppo veloce");
    processes.iter().for_each(|process| end(process));
}

/// Il lavoro in secondo piano di programmi veri, con ogni profilo: conteso con le applicazioni e da solo.
fn check_profiles(info: &BootInfo<'_>) {
    let file = module(info, "programma");
    let processors = nova_hal::online_processors();
    let start = |class| -> Vec<_> {
        (0..processors)
            .map(|_| spin(file, 1, class, UNLIMITED))
            .collect()
    };
    let time = |processes: &[Arc<Process>]| -> u64 {
        processes
            .iter()
            .map(|process| process.processor_time())
            .sum()
    };
    let mut results = Vec::new();
    // Alla fine si torna al primo: un profilo non deve lasciare tracce.
    for profile in [
        Profile::Balanced,
        Profile::Performance,
        Profile::Efficiency,
        Profile::Balanced,
    ] {
        let background = start(Class::Background);
        threads::set_profile(profile);
        sleep(200);
        let measure = |processes: &[Arc<Process>]| {
            let (before, begin) = (time(processes), time::now());
            sleep(3000);
            let whole = (time::now() - begin).as_nanos() as u64 * processors as u64;
            (time(processes) - before) * 1000 / whole
        };
        let alone = measure(&background);
        let foreground = start(Class::Interactive);
        sleep(200);
        let before = time(&foreground);
        let begin = time::now();
        let contended = measure(&background);
        let whole = (time::now() - begin).as_nanos() as u64 * processors as u64;
        let first = (time(&foreground) - before) * 1000 / whole;
        println!(
            "{profile:?}: secondo piano {alone} millesimi da solo e {contended} con applicazioni che ne usano {first}"
        );
        foreground.iter().for_each(|process| end(process));
        background.iter().for_each(|process| end(process));
        results.push([alone, contended, first]);
    }
    let [balanced, performance, efficiency, again] = results[..] else {
        panic!("misure assenti");
    };
    for [alone, contended, first] in [balanced, again] {
        assert!(alone > 900, "processori lasciati liberi");
        assert!((80..=140).contains(&contended), "quota diversa da un nono");
        assert!(first > 800, "applicazioni rallentate");
    }
    let [alone, contended, first] = performance;
    assert!(alone > 900, "processori lasciati liberi");
    assert!(
        (10..=50).contains(&contended),
        "quota diversa da un trentatreesimo"
    );
    assert!(first > balanced[2], "applicazioni non favorite");
    let [alone, contended, first] = efficiency;
    assert!((200..=270).contains(&alone), "limite diverso da un quarto");
    // Il limite è più alto, ma un ritardo del computer ospite conta come tempo usato: basta che nessuno resti fermo.
    assert!((40..=140).contains(&contended), "secondo piano fermo");
    assert!(first > 800, "applicazioni rallentate");
    check_application_profiles(file);
    println!("Profili provati");
}

/// Come le applicazioni si dividono il tempo conteso, tutte ordinarie: ogni profilo cambia una cosa sola, e con gli altri
/// quella resta uguale.
fn check_application_profiles(file: &'static [u8]) {
    const PROGRAMS: u64 = 8;
    let program = Program::from_boot(file);
    let whole = |processes: &[&Arc<Process>]| -> Vec<u64> {
        let time = |process: &Arc<Process>| process.usage().map_or(0, |usage| usage.processor);
        processes.iter().map(|process| time(process)).collect()
    };
    // Millesimi del tempo di tutte, mentre se lo contendono.
    let measure = |time: &dyn Fn() -> Vec<u64>| -> Vec<u64> {
        sleep(200);
        let before = time();
        sleep(3000);
        let used: Vec<_> = time().iter().zip(before).map(|(a, b)| a - b).collect();
        let all: u64 = used.iter().sum();
        used.iter().map(|time| time * 1000 / all).collect()
    };
    let near = |share: u64, expected: u64| share.abs_diff(expected) <= expected / 5;
    for profile in [
        Profile::Balanced,
        Profile::Gaming,
        Profile::Creative,
        Profile::Development,
        Profile::Balanced,
    ] {
        threads::set_profile(profile);

        // Un gioco e un altro programma, con gli stessi thread. La finestra in uso passa poi al secondo.
        let threads = nova_hal::online_processors() as u64;
        let pair = [(); 2].map(|()| spin(file, threads, Class::Interactive, UNLIMITED));
        assert!(pair[0].set_focus(), "applicazione non riconosciuta");
        let first = measure(&|| whole(&[&pair[0], &pair[1]]));
        assert!(pair[1].set_focus(), "applicazione non riconosciuta");
        let second = measure(&|| whole(&[&pair[0], &pair[1]]));
        let favored = if profile == Profile::Gaming { 800 } else { 500 };
        println!(
            "{profile:?}: l'applicazione in uso riceve {} millesimi, poi l'altra {}",
            first[0], second[1]
        );
        assert!(
            near(first[0], favored) && near(second[1], favored),
            "applicazione in uso"
        );
        assert!(first[1] > 100 && second[0] > 100, "applicazione ferma");
        threads::set_focus(None);
        pair.iter().for_each(|process| end(process));

        // Un rendering con quattro thread, e altre con uno solo.
        let mut all = Vec::from([spin(file, 4, Class::Interactive, UNLIMITED)]);
        all.extend((0..threads).map(|_| spin(file, 1, Class::Interactive, UNLIMITED)));
        let shares = measure(&|| whole(&all.iter().collect::<Vec<_>>()));
        let equal = 1000 / (threads + 1);
        let render = if profile == Profile::Creative {
            4000 / (threads + 4)
        } else {
            equal
        };
        println!("{profile:?}: un'applicazione con quattro thread, poi con uno: {shares:?}");
        assert!(near(shares[0], render), "applicazione con più thread");
        assert!(
            shares[1..].iter().all(|share| *share > 100),
            "applicazione ferma"
        );
        all.iter().for_each(|process| end(process));

        // Un ambiente di sviluppo con un thread proprio, e i programmi che ha avviato.
        let [near_end, far] = endpoints();
        let editor = Setup {
            capability: Some(capability(Object::Endpoint(far))),
            pages: 40 * PROCESS_PAGES,
            limits: Some(UNLIMITED),
            ..Setup::new(file, Behavior::SpinWithPrograms, PROGRAMS)
        }
        .start();
        send_program(&near_end, &program, 0, &[]);
        let shares = measure(&|| {
            let own = editor.processor_time();
            Vec::from([own, whole(&[&editor])[0].saturating_sub(own)])
        });
        println!("{profile:?}: un'applicazione, e i programmi che ha avviato: {shares:?}");
        // Senza il profilo le spetta un nono.
        let expected = if profile == Profile::Development {
            400..=600
        } else {
            80..=200
        };
        assert!(
            expected.contains(&shares[0]),
            "applicazione con altri programmi"
        );
        assert!(shares[1] > 400, "programmi avviati fermi");
        send(&near_end, 0, &[], []);
        expect_success(&editor, "applicazione con altri programmi");
    }
    expect_no_objects();
}

/// Un programma che ne avvia altri senza fine si ferma al proprio limite, e gli altri lavorano.
fn check_group_threads(file: &[u8], program: &Arc<Program>) {
    const THREADS: usize = 24;
    let [near, far] = endpoints();
    let greedy = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 40 * PROCESS_PAGES,
        limits: Some(Limits {
            threads: THREADS,
            time: None,
        }),
        ..Setup::new(file, Behavior::Multiply, THREADS as u64)
    }
    .start();
    send_program(&near, program, 0, &[]);
    for attempt in 0.. {
        match near.receive(0, 0) {
            Received::Message(_) => break,
            Received::Empty if attempt < 2000 => sleep(5),
            _ => panic!("limite di thread non raggiunto"),
        }
    }
    let other = start(file, Behavior::Normal, 7);
    assert!(other.wait() == ProgramOutcome::Exited(7), "altri bloccati");
    send(&near, 0, &[], []);
    expect_success(&greedy, "limite di thread");
}

/// Generatori di numeri casuali virtuali: il primo si può ripristinare, il secondo no.
fn generators() -> [Arc<Device>; 2] {
    let is_generator =
        |device: &Arc<Device>| (device.function.vendor, device.function.device) == (0x1af4, 0x1044);
    let mut found: Vec<_> = device::all().into_iter().filter(is_generator).collect();
    found.sort_by_key(|device| !device.can_reset());
    let resettable: Vec<_> = found.iter().map(|device| device.can_reset()).collect();
    match <[_; 2]>::try_from(found) {
        Ok(found) if resettable == [true, false] => found,
        _ => panic!("dispositivi di prova diversi da quelli attesi"),
    }
}

/// Dischi virtuali, nell'ordine in cui li collega tools/nova-dev.
fn disks<const N: usize>() -> [Object; N] {
    let is_disk = |device: &Arc<Device>| {
        let function = &device.function;
        (function.vendor, function.device) == (0x1af4, 0x1042)
            || (function.class, function.subclass) == (1, 8)
    };
    let mut disks: Vec<_> = device::all().into_iter().filter(is_disk).collect();
    disks.sort_by_key(|device| device.function.address.bus);
    match <[_; N]>::try_from(disks) {
        Ok(disks) => disks.map(Object::Device),
        Err(_) => panic!("dischi di prova diversi da quelli attesi"),
    }
}

fn program_object(info: &BootInfo<'_>, name: &str) -> Object {
    Object::Program(Program::from_boot(module(info, name)))
}

/// Servizio dei file su una partizione, o programmi che vi si trovano. Al termine tools/nova-dev
/// controlla il disco con gli strumenti di Linux.
fn check_files(info: &BootInfo<'_>, behavior: Behavior) {
    let [disk] = disks();
    let [manager, driver, storage] =
        ["dispositivi", "driver-disco", "file"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, storage, disk]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        // Con margine: la memoria condivisa di un programma finito torna libera poco dopo. Le immagini
        // di uno schermo occupano da sole oltre 100 MiB.
        pages: match behavior {
            Behavior::DrawInterface => 210 * PROCESS_PAGES,
            Behavior::RunLinuxDynamic
            | Behavior::RunLinuxThreads
            | Behavior::RunLinuxShell
            | Behavior::UseShell
            | Behavior::RunLinuxTerminal
            | Behavior::RunLinuxSignals => 96 * PROCESS_PAGES,
            _ => 48 * PROCESS_PAGES,
        },
        ..Setup::new(module(info, "programma"), behavior, 0)
    }
    .start();
    expect_success(&test, "servizio dei file");
    drop((near, test));
    expect_no_objects();
}

/// Un programma per Linux, con un disco e la rete.
fn check_linux_network(info: &BootInfo<'_>) {
    let [disk] = disks();
    let program = |name| program_object(info, name);
    let [near, far] = endpoints();
    let files = ["dispositivi", "driver-disco", "file"].map(program);
    let [manager, driver, storage] = files;
    send(&near, 0, &[], [manager, driver, storage, disk]);
    let network = ["dispositivi", "driver-rete", "rete"].map(program);
    let [manager, driver, service] = network;
    send(&near, 0, &[], [manager, driver, service, network_card()]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 112 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::RunLinuxNetwork, 0)
    }
    .start();
    expect_success(&test, "programmi per Linux in rete");
    drop((near, test));
    expect_no_objects();
}

/// Partizioni usate tramite il gestore dei volumi.
fn check_volumes(info: &BootInfo<'_>, behavior: Behavior) {
    let [disk] = disks();
    let [manager, driver, storage, volumes, faulty] =
        ["dispositivi", "driver-disco", "file", "volumi", "programma"]
            .map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, storage, disk]);
    send(&near, 0, &[], [volumes, faulty]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 45 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), behavior, 0)
    }
    .start();
    expect_success(&test, "gestore dei volumi");
    drop((near, test));
    expect_no_objects();
}

/// Il sistema completo riparte quando un suo componente si interrompe, poi si chiude da solo.
fn check_system(info: &BootInfo<'_>) {
    let Some(system) = system::start(info) else {
        panic!("programma iniziale assente");
    };
    let mut previous = Vec::new();
    // Nell'ordine di avvio: gestore dei dispositivi, gestore dei volumi, gestore dei servizi,
    // sessione.
    for (index, name) in ["dispositivi", "volumi", "servizi", "sessione"]
        .into_iter()
        .enumerate()
    {
        let components = loop {
            assert!(!system.has_ended(), "sistema terminato prima del previsto");
            let components = process::children(&system);
            let is_new = |process| !previous.iter().any(|old| Arc::ptr_eq(old, process));
            if components.len() == 4 && components.iter().all(is_new) {
                break components;
            }
            sleep(5);
        };
        // Di solito il sistema ha già finito di avviarsi. Deve riprendersi anche in caso contrario.
        sleep(100);
        println!("Fermo un componente: {name}");
        components[index].kill();
        previous = components;
    }
    let outcome = system::wait(&system);
    assert!(
        outcome == ProgramOutcome::Exited(0),
        "programma iniziale interrotto: {outcome:?}"
    );
    drop((system, previous));
    expect_no_objects();
}

/// Il sistema completo gestisce più sessioni, poi si chiude da solo.
fn check_sessions(info: &BootInfo<'_>) {
    let Some(system) = system::start(info) else {
        panic!("programma iniziale assente");
    };
    let outcome = system::wait(&system);
    if outcome == ProgramOutcome::Exited(RESTART_CODE) {
        power::restart();
    }
    assert!(
        outcome == ProgramOutcome::Exited(0),
        "programma iniziale interrotto: {outcome:?}"
    );
    drop(system);
    expect_no_objects();
}

/// Dischi virtuali usati tramite il gestore dei dispositivi. Al termine tools/nova-dev ne controlla
/// il contenuto.
fn check_disks(info: &BootInfo<'_>) {
    let [disk, read_only] = disks();
    let [manager, driver] = ["dispositivi", "driver-disco"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, disk, read_only]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        // Compresa la memoria non contigua, che il driver deve rifiutare.
        pages: 12 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UseDisks, 0)
    }
    .start();
    expect_success(&test, "dischi");
    drop((near, test));
    expect_no_objects();
}

/// Due dischi del controller SATA della scheda madre, che non prevede il ripristino.
fn check_sata(info: &BootInfo<'_>) {
    let is_controller =
        |device: &Arc<Device>| (device.function.class, device.function.subclass) == (0x01, 0x06);
    let Some(controller) = device::all().into_iter().find(is_controller) else {
        panic!("controller SATA assente");
    };
    assert!(!controller.can_reset(), "controller ripristinabile");
    let [manager, driver] = ["dispositivi", "driver-sata"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, Object::Device(controller)]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 12 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UseSataDisks, 0)
    }
    .start();
    expect_success(&test, "dischi SATA");
    drop((near, test));
    expect_no_objects();
}

fn network_card() -> Object {
    /// VirtIO, due schede Intel e una Realtek.
    const CARDS: [(u16, u16); 4] = [
        (0x1af4, 0x1041),
        (0x8086, 0x10d3),
        (0x8086, 0x10c9),
        (0x10ec, 0x8139),
    ];
    let is_card =
        |device: &Arc<Device>| CARDS.contains(&(device.function.vendor, device.function.device));
    let card = device::all().into_iter().find(is_card);
    let Some(card) = card.map(Object::Device) else {
        panic!("scheda di rete assente");
    };
    card
}

/// Scheda di rete virtuale usata tramite il gestore dei dispositivi.
fn check_network(info: &BootInfo<'_>) {
    let card = network_card();
    let [manager, driver, service] =
        ["dispositivi", "driver-rete", "rete"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, card, service]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 16 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UseNetwork, 0)
    }
    .start();
    expect_success(&test, "rete");
    drop((near, test));
    expect_no_objects();
}

/// Due schede audio usate tramite il gestore dei dispositivi. Al termine tools/nova-dev
/// controlla il suono riprodotto.
fn check_sound(info: &BootInfo<'_>) {
    let [Some(speaker), Some(microphone)] = sound_cards() else {
        panic!("schede audio assenti");
    };
    let [manager, driver, service] =
        ["dispositivi", "driver-audio", "audio"].map(|name| program_object(info, name));
    let first = [manager, driver, speaker, microphone];
    use_sound(info, first, [service], Behavior::UseSound);
}

/// Cuffie USB, collegate e tolte da tools/nova-dev, e una scheda audio.
fn check_usb_sound(info: &BootInfo<'_>) {
    let [Some(speaker), _] = sound_cards() else {
        panic!("scheda audio assente");
    };
    let programs = ["dispositivi", "driver-audio", "driver-usb", "audio"];
    let programs = programs.map(|name| program_object(info, name));
    let devices = [speaker, Object::Device(usb_controller())];
    use_sound(info, programs, devices, Behavior::UseUsbSound);
}

fn sound_cards() -> [Option<Object>; 2] {
    const MULTIMEDIA: u8 = 4;
    let is_card = |device: &Arc<Device>| device.function.class == MULTIMEDIA;
    let mut cards = device::all().into_iter().filter(is_card);
    [cards.next(), cards.next()].map(|card| card.map(Object::Device))
}

/// Esegue una prova che riceve questi oggetti con due messaggi, mentre altri programmi non lasciano mai liberi i
/// processori.
fn use_sound<const N: usize>(
    info: &BootInfo<'_>,
    first: [Object; 4],
    second: [Object; N],
    behavior: Behavior,
) {
    let [near, far] = endpoints();
    let busy: Vec<_> = (0..4)
        .map(|_| spin(module(info, "programma"), 2, Class::Interactive, UNLIMITED))
        .collect();
    send(&near, 0, &[], first);
    send(&near, 0, &[], second);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 16 * PROCESS_PAGES,
        is_supervisor: true,
        ..Setup::new(module(info, "programma"), behavior, 0)
    }
    .start();
    expect_success(&test, "audio");
    busy.iter().for_each(|process| end(process));
    drop(busy);
    drop((near, test));
    expect_no_objects();
}

/// Schermi virtuali usati tramite il gestore dei dispositivi. tools/nova-dev controlla che cosa mostrano.
fn check_screens(info: &BootInfo<'_>) {
    let is_card =
        |device: &Arc<Device>| (device.function.vendor, device.function.device) == (0x1af4, 0x1050);
    let Some(card) = device::all().into_iter().find(is_card) else {
        panic!("scheda grafica assente");
    };
    let [manager, driver] =
        ["dispositivi", "driver-schermo"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, Object::Device(card)]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 12 * PROCESS_PAGES + IMAGE_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UseScreens, 0)
    }
    .start();
    expect_success(&test, "schermi");
    drop((near, test));
    expect_no_objects();
}

/// Dispositivi di input usati tramite il gestore dei dispositivi. tools/nova-dev li aziona.
fn check_inputs(info: &BootInfo<'_>) {
    let is_input =
        |device: &Arc<Device>| (device.function.vendor, device.function.device) == (0x1af4, 0x1052);
    let mut inputs = device::all().into_iter().filter(is_input);
    let mut next = || match inputs.next() {
        Some(device) => Object::Device(device),
        None => panic!("dispositivo di input assente"),
    };
    let [manager, driver] = ["dispositivi", "driver-input"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver]);
    send(&near, 0, &[], [next(), next(), next(), next()]);
    drop(inputs);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        is_supervisor: true,
        pages: 12 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UseInputs, 0)
    }
    .start();
    expect_success(&test, "input");
    drop((near, test));
    expect_no_objects();
}

/// Tastiera e mouse PS/2 usati tramite il gestore dei dispositivi. tools/nova-dev li aziona.
fn check_ps2(info: &BootInfo<'_>) {
    let is_controller = |device: &Arc<Device>| {
        [device.function.vendor, device.function.device] == nova_abi::KEYBOARD_CONTROLLER
    };
    let Some(controller) = device::all().into_iter().find(is_controller) else {
        panic!("controller PS/2 assente");
    };
    let [manager, driver] = ["dispositivi", "driver-input"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, Object::Device(controller)]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        is_supervisor: true,
        pages: 12 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UsePs2, 0)
    }
    .start();
    expect_success(&test, "PS/2");
    drop((near, test));
    expect_no_objects();
}

/// Un controller USB usato tramite il gestore dei dispositivi. tools/nova-dev aziona, collega e toglie i
/// dispositivi.
fn check_usb(info: &BootInfo<'_>, behavior: Behavior) {
    let [manager, driver] = ["dispositivi", "driver-usb"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    let controller = Object::Device(usb_controller());
    send(&near, 0, &[], [manager, driver, controller]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 12 * PROCESS_PAGES,
        is_supervisor: true,
        ..Setup::new(module(info, "programma"), behavior, 0)
    }
    .start();
    expect_success(&test, "usb");
    drop((near, test));
    expect_no_objects();
}

/// Dischi esterni usati tramite il gestore dei volumi.
fn check_external_disks(info: &BootInfo<'_>) {
    let [manager, driver, storage, volumes] =
        ["dispositivi", "driver-usb", "file", "volumi"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    let controller = Object::Device(usb_controller());
    send(&near, 0, &[], [manager, driver, controller]);
    send(&near, 0, &[], [storage, volumes]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 48 * PROCESS_PAGES,
        is_supervisor: true,
        ..Setup::new(module(info, "programma"), Behavior::UseExternalDisks, 0)
    }
    .start();
    expect_success(&test, "dischi esterni");
    drop((near, test));
    expect_no_objects();
}

fn usb_controller() -> Arc<Device> {
    let mut devices = device::all().into_iter();
    let is_usb =
        |device: &Arc<Device>| (device.function.class, device.function.subclass) == (0x0c, 0x03);
    let Some(controller) = devices.find(is_usb) else {
        panic!("controller USB assente");
    };
    controller
}

/// Lo schermo del firmware usato tramite il gestore dei dispositivi. A ogni messaggio del programma il
/// kernel rilegge la memoria video.
fn check_firmware_screen(info: &BootInfo<'_>) {
    const DISPLAY: u8 = 3;
    let Ok(Some(screen)) = info.framebuffer() else {
        panic!("schermo assente");
    };
    let mut devices = device::all().into_iter();
    let Some(card) = devices.find(|device| device.function.class == DISPLAY) else {
        panic!("scheda grafica assente");
    };
    let [manager, driver] =
        ["dispositivi", "driver-schermo-avvio"].map(|name| program_object(info, name));
    let [near, far] = endpoints();
    send(&near, 0, &[], [manager, driver, Object::Device(card)]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 32 * PROCESS_PAGES,
        ..Setup::new(module(info, "programma"), Behavior::UseFirmwareScreen, 0)
    }
    .start();
    loop {
        match near.receive(16, 0) {
            Received::Message(message) => {
                let (words, _) = message.data().as_chunks();
                let [image, width, height, zone] =
                    [0, 1, 2, 3].map(|index| u32::from_le_bytes(words[index]));
                // Gli stessi valori sono in userland/nova-test-program, `screen.rs`.
                let expected = |x: u32, y: u32| {
                    if x >= width || y >= height {
                        return 0;
                    }
                    let is_zone = (100..400).contains(&x) && (50..250).contains(&y);
                    let image = if is_zone { zone } else { image };
                    let value = x.wrapping_mul(0x01_0203) ^ y.wrapping_mul(0x03_0501);
                    value.wrapping_add(image.wrapping_mul(0x12_3457))
                };
                let wrong = boot_screen::compare(&screen, expected);
                assert!(
                    matches!(wrong, Ok(0)),
                    "immagine {image}: punti errati {wrong:?}"
                );
                send(&near, 0, &[], []);
            }
            Received::Closed => break,
            _ => {
                let _ = time::sleep(Duration::from_millis(5));
            }
        }
    }
    expect_success(&test, "schermo del firmware");
    drop((near, test));
    expect_no_objects();
}

/// Con l'unità AMD di QEMU 8.2, che non distingue i dispositivi oltre un collegamento tra bus e che, se una tabella è
/// vuota, rifiuta gli accessi senza registrarli.
fn check_amd_boundary(info: &BootInfo<'_>) {
    let [_, device] = generators();
    check_boundary(info, &device);
    let test = Setup {
        capability: Some(capability(Object::Device(Arc::clone(&device)))),
        ..Setup::new(module(info, "programma"), Behavior::UseDevice, 1)
    };
    expect_success(&test.start(), "uso del dispositivo");
    assert!(!device::can_access_memory(&device), "dispositivo attivo");
    expect_no_objects();
    println!("Uso di un dispositivo provato");
}

/// Un driver non può usare il proprio dispositivo per scrivere nella memoria di altri.
fn check_boundary(info: &BootInfo<'_>, device: &Arc<Device>) {
    const PATTERN: u64 = 0x5a5a_a5a5_5a5a_a5a5;
    assert!(isolation::is_active(), "isolamento assente");
    let program = module(info, "programma");
    let mut tables = TablePages::new(None, false);
    let Some(page) = tables.allocate() else {
        panic!("memoria esaurita");
    };
    let words = || (page..page + PAGE_SIZE).step_by(8);
    for address in words() {
        tables.write(address, PATTERN);
    }
    let reach = Setup {
        capability: Some(capability(Object::Device(Arc::clone(device)))),
        ..Setup::new(program, Behavior::ReachOtherMemory, page)
    };
    expect_success(&reach.start(), "memoria altrui");
    let attach = Setup {
        capability: Some(capability(Object::Device(Arc::clone(device)))),
        pages: PROCESS_PAGES + IMAGE_PAGES,
        // Il programma precedente lo ha già usato.
        ..Setup::new(
            program,
            Behavior::AttachMemory,
            u64::from(!device.can_reset()),
        )
    };
    expect_success(&attach.start(), "memoria condivisa");
    println!("Memoria condivisa con un dispositivo provata");
    assert!(
        words().all(|address| tables.read(address) == PATTERN),
        "memoria altrui modificata"
    );
    tables.release(page);
    expect_no_objects();
    println!("Memoria altrui protetta");
}

fn check_devices(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    let [device, fixed] = generators();
    let start = |device: &Arc<Device>, behavior, argument| {
        Setup {
            capability: Some(capability(Object::Device(Arc::clone(device)))),
            ..Setup::new(program, behavior, argument)
        }
        .start()
    };
    // Il primo uso mappa per sempre la tabella degli interrupt.
    expect_success(&start(&device, Behavior::UseDevice, 0), "uso");
    let free = settled_free_frames(program);
    for _ in 0..2 {
        expect_success(&start(&device, Behavior::UseDevice, 0), "uso ripetuto");
        assert!(!device::can_access_memory(&device), "dispositivo attivo");
        expect_free_frames(free);
    }
    println!("Uso di un dispositivo provato");

    let outcome = start(&device, Behavior::ReachInterruptTable, 0).wait();
    assert!(
        outcome == ProgramOutcome::Failed(error::MEMORY),
        "tabella degli interrupt: {outcome:?}"
    );
    for round in 0..4 {
        let forced = round % 2;
        let process = start(&device, Behavior::AbandonDevice, forced);
        if forced != 0 {
            while !device::can_access_memory(&device) {
                sleep(1);
            }
            sleep(5);
            process.kill();
        }
        process.wait();
        assert!(!device::can_access_memory(&device), "dispositivo attivo");
        expect_free_frames(free);
        expect_success(&start(&device, Behavior::UseDevice, 0), "uso successivo");
    }
    expect_no_objects();
    println!("Dispositivo abbandonato e ripreso");

    expect_success(&start(&fixed, Behavior::AbandonDevice, 0), "abbandono");
    if isolation::is_active() {
        // Non raggiunge più la memoria di prima: il driver successivo lo ripristina da sé.
        expect_success(&start(&fixed, Behavior::UseDevice, 1), "uso successivo");
    } else {
        expect_success(&start(&fixed, Behavior::FindLostDevice, 0), "rifiuto");
    }
    assert!(!device::can_access_memory(&fixed), "dispositivo attivo");
    expect_no_objects();
    println!("Dispositivo senza ripristino provato");
}

/// Processi che chiamano il kernel a caso, quattro insieme, qualche volta fermati mentre lo fanno.
fn check_random_calls(info: &BootInfo<'_>) {
    const ROUNDS: u64 = 30;
    const TOGETHER: u64 = 4;
    let file = module(info, "programma");
    let program = Program::from_boot(file);
    let [device, _] = generators();
    // Il primo uso mappa per sempre la tabella degli interrupt.
    let first_use = Setup {
        capability: Some(capability(Object::Device(Arc::clone(&device)))),
        ..Setup::new(file, Behavior::UseDevice, 0)
    };
    expect_success(&first_use.start(), "primo uso");
    // Molti thread insieme usano più indirizzi del kernel che nelle altre prove. Le tabelle che li descrivono restano.
    drop(new_pages(8192));
    let mut random = Random(0x2f6e_51c3);
    let (mut ended, mut failed, mut stopped) = (0, 0, 0);
    let mut settled = None;
    for round in 0..ROUNDS {
        let processes: Vec<_> = (0..TOGETHER)
            .map(|index| {
                let [near, far] = endpoints();
                let process = Setup {
                    capability: Some(capability(Object::Endpoint(far))),
                    pages: 6 * PROCESS_PAGES,
                    can_place: index % 2 == 0,
                    ..Setup::new(file, Behavior::RandomCalls, round * TOGETHER + index)
                }
                .start();
                if index == 0 {
                    let device = Object::Device(Arc::clone(&device));
                    send(
                        &near,
                        0,
                        &[],
                        [Object::Program(Arc::clone(&program)), device],
                    );
                } else {
                    send_program(&near, &program, 0, &[]);
                }
                (process, near)
            })
            .collect();
        if round % 3 == 2 {
            sleep(random.below(200) as u64);
            processes.iter().for_each(|(process, _)| process.kill());
        }
        for (process, _) in &processes {
            match process.wait() {
                ProgramOutcome::Exited(0) => ended += 1,
                ProgramOutcome::Failed(_) => failed += 1,
                ProgramOutcome::Stopped if round % 3 == 2 => stopped += 1,
                outcome => panic!("chiamate a caso, giro {round}: {outcome:?}"),
            }
        }
        drop(processes);
        // I programmi avviati da questi possono ancora lavorare.
        let start = time::now();
        while object::live_objects() > 0 && time::now() - start < Duration::from_secs(20) {
            sleep(5);
        }
        expect_no_objects();
        assert!(!device::can_access_memory(&device), "dispositivo attivo");
        if round % 10 == 9 {
            println!("Giro {round}: {ended} finiti, {failed} terminati, {stopped} fermati");
            sleep(200);
            let (used, mapped) = heap::usage();
            let now = (used, mapped, memory::free_frames());
            // Lo heap può crescere nei momenti di maggiore uso, ma a riposo non deve contenere di più.
            let (first_used, last_mapped, last_free) = *settled.get_or_insert(now);
            assert!(
                used == first_used && (mapped != last_mapped || now.2 == last_free),
                "memoria non restituita: {settled:?}, poi {now:?}"
            );
            settled = Some(now);
        }
    }
    assert!(ended > failed, "i programmi terminano troppo presto");
    // Il kernel deve ancora servire un programma corretto.
    expect_success(&start(file, Behavior::Normal, 0), "uso normale");
    println!("Chiamate a caso provate");
}

fn check_drivers(info: &BootInfo<'_>) {
    let program = module(info, "programma");
    let [device, _] = generators();
    let use_device = || {
        let setup = Setup {
            capability: Some(capability(Object::Device(Arc::clone(&device)))),
            ..Setup::new(program, Behavior::UseDevice, 0)
        };
        expect_success(&setup.start(), "uso diretto");
    };
    use_device();
    // Prima della misura: lo heap cresce per contenerli e non si riduce più.
    let load = |name| Object::Program(Program::from_boot(module(info, name)));
    let programs = ["dispositivi", "driver-casuale", "programma"].map(load);
    let free = settled_free_frames(program);

    let [near, far] = endpoints();
    let [manager, driver, faulty] = programs;
    let device_object = Object::Device(Arc::clone(&device));
    send(&near, 0, &[], [manager, driver, faulty, device_object]);
    let test = Setup {
        capability: Some(capability(Object::Endpoint(far))),
        pages: 8 * PROCESS_PAGES,
        ..Setup::new(program, Behavior::ManageDrivers, 0)
    }
    .start();
    expect_success(&test, "gestore dei dispositivi");
    drop((near, test));
    assert!(!device::can_access_memory(&device), "dispositivo attivo");
    expect_no_objects();
    expect_free_frames(free);
    use_device();
    println!("Gestore dei dispositivi provato");
}
