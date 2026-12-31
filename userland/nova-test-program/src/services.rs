//! Prove di avvio di altri programmi.

use alloc::vec;
use alloc::vec::Vec;
use core::ptr;
use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Handle, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::process::{
    Launch, Limits, Outcome, Priority, Process, Profile, Program, own_usage, usage, watch_memory,
};
use nova_rt::{Call, CallError, Rights};

use crate::arch;
use crate::behavior::Behavior;
use crate::ipc::{NOW, REQUEST, channel, expect, ok, one_handle, raw, text};
use crate::placed;

/// Pagine sufficienti a un programma che non chiede memoria.
const PAGES: u64 = 384;

fn wait_outcome(process: &Process) -> Outcome {
    ok(wait(&[&process.0], None));
    match ok(process.outcome()) {
        Some(outcome) => outcome,
        None => panic!("esito assente dopo la fine"),
    }
}

/// Chi ha avviato un programma sa quanto consuma.
fn check_usage(program: &Program) {
    let launch = Launch {
        pages: PAGES,
        arguments: [Behavior::Spin as u64, 0],
        limits: Limits {
            threads: 1,
            ..Limits::NONE
        },
        ..Launch::ORDINARY
    };
    // Prima di avviarlo: può già lavorare mentre questo programma riprende.
    let start = nova_rt::now();
    let child = ok(program.start_with(&launch, None));
    let pause = Duration::from_millis(50);
    ok(nova_rt::sleep(pause));
    let first = ok(usage(&child.0));
    ok(nova_rt::sleep(pause));
    let second = ok(usage(&child.0));
    let elapsed = (nova_rt::now() - start).as_nanos();
    assert!(
        first.processor < second.processor && u128::from(second.processor) <= elapsed,
        "tempo di processore errato: {} e {} ns in {elapsed}",
        first.processor,
        second.processor
    );
    assert!(
        first.limit == PAGES && first.pages > 0 && first.pages <= PAGES && first.processors > 0,
        "memoria in uso errata"
    );
    // Di sé stesso un programma lo sa senza alcun handle.
    let own = ok(own_usage());
    assert!(
        own.pages > first.limit && own.pages <= own.limit,
        "memoria propria errata"
    );
    let observer = ok(child.0.duplicate(Rights::WAIT));
    expect(usage(&observer), CallError::Rights);
    let event = ok(Event::new());
    expect(usage(&event.0), CallError::Rights);
    expect(
        raw(Call::GetUsage, [child.0.raw(), 0, 0]),
        CallError::Address,
    );
    // Un programma, anche con tutti i diritti, non può cambiare la data del computer.
    let date = nova_rt::date();
    expect(nova_rt::correct_date(&child.0, 3600), CallError::Rights);
    let memory = ok(SharedMemory::new(4096));
    expect(nova_rt::correct_date(&memory.0, 3600), CallError::Handle);
    assert!(
        nova_rt::date()
            .zip(date)
            .is_none_or(|(now, before)| now - before < Duration::from_mins(1)),
        "data modificata"
    );
    // Né il profilo del sistema, neanche con un numero che non esiste.
    for profile in Profile::ALL {
        expect(nova_rt::set_profile(&child.0, profile), CallError::Rights);
        expect(nova_rt::set_profile(&memory.0, profile), CallError::Handle);
    }
    expect(
        raw(
            Call::SetProfile,
            [memory.0.raw(), Profile::ALL.len() as u64, 0],
        ),
        CallError::Argument,
    );
    expect(raw(Call::SetProfile, [0, 0, 0]), CallError::Handle);
    // Né scegliere l'applicazione favorita, neanche se è la propria o una che ha avviato.
    for application in [None, Some(&child.0)] {
        expect(nova_rt::set_focus(&child.0, application), CallError::Rights);
        expect(
            nova_rt::set_focus(&memory.0, application),
            CallError::Rights,
        );
    }
    expect(raw(Call::SetFocus, [0, 0, 0]), CallError::Handle);
    // Né sospendere il computer, o sapere se si può.
    expect(nova_rt::suspend(&child.0), CallError::Rights);
    expect(nova_rt::suspend(&memory.0), CallError::Handle);
    expect(nova_rt::can_suspend(&child.0), CallError::Rights);
    expect(raw(Call::Suspend, [0, 1, 0]), CallError::Handle);
    ok(child.stop());
    let _ = wait_outcome(&child);
    expect(usage(&child.0), CallError::Closed);
}

/// Un blocco grande torna al sistema anche se quelli vicini restano, e cambia dimensione senza perdere il contenuto.
fn check_heap() {
    const SIZE: usize = 1 << 20;
    const LARGE: u64 = SIZE as u64 / 4096;
    let used = || ok(own_usage()).pages;
    crate::HEAP.release();
    let before = used();
    let [first, second, third] = [1_u8, 2, 3].map(|value| vec![value; SIZE]);
    assert!(used() >= before + 3 * LARGE, "blocchi non contati");
    drop(second);
    crate::HEAP.release();
    assert!(used() < before + 5 * LARGE / 2, "blocco non restituito");
    let zeros = {
        drop(first);
        vec![0_u8; SIZE - 5000]
    };
    assert!(zeros.iter().all(|byte| *byte == 0), "blocco non azzerato");
    let mut text = third;
    text.truncate(5);
    for size in [SIZE + 9000, SIZE, 100, 5] {
        text.reserve_exact(size - text.len());
        text.shrink_to(size);
        assert!(text == [3; 5], "contenuto perso");
    }
    drop((zeros, text));
    crate::HEAP.release();
    assert!(used() < before + LARGE / 4, "memoria trattenuta");
}

/// Un programma sa quando la sua memoria, con quella di chi ha avviato, esce da un intervallo.
fn check_memory_watch(program: &Program) {
    const SIZE: usize = 64 * 4096;
    let event = ok(Event::new());
    let is_told = || match wait(&[&event.0], Some(Duration::from_millis(100))) {
        Ok(_) => true,
        Err(CallError::TimedOut) => false,
        Err(error) => panic!("avviso non atteso: {error:?}"),
    };
    let used = ok(own_usage()).pages;
    ok(watch_memory(&event, 0..=used + 40));
    assert!(!is_told(), "avviso senza motivo");
    let memory = ok(SharedMemory::new(SIZE));
    assert!(is_told() && !is_told(), "memoria cresciuta senza avviso");
    ok(watch_memory(&event, used + 40..=u64::MAX));
    assert!(!is_told(), "avviso senza motivo");
    drop(memory);
    assert!(is_told(), "memoria restituita senza avviso");
    // Conta anche ciò che usano gli altri, e chi è già fuori lo sa subito.
    ok(watch_memory(&event, 0..=used + PAGES / 2));
    let child = ok(program.start(PAGES, [Behavior::Spin as u64, 0], None));
    assert!(is_told(), "programma avviato senza avviso");
    ok(watch_memory(&event, 0..=0));
    assert!(is_told(), "limite già superato");
    ok(watch_memory(&event, 0..=used));
    ok(child.stop());
    let _ = wait_outcome(&child);
    let watched = ok(event.0.duplicate(Rights::WAIT));
    for (handle, error) in [
        (watched.raw(), CallError::Rights),
        (child.0.raw(), CallError::Rights),
        (ok(SharedMemory::new(4096)).0.raw(), CallError::Rights),
        (u64::MAX, CallError::Handle),
    ] {
        expect(raw(Call::WatchMemory, [handle, 0, 0]), error);
    }
    let _ = is_told();
    ok(raw(Call::WatchMemory, [0; 3]));
    drop(ok(SharedMemory::new(SIZE)));
    assert!(!is_told(), "richiesta non tolta");
}

pub(crate) fn start_programs(handle: u64) {
    let owner = channel(handle);
    let program = Program(one_handle(ok(owner.receive(&mut [], None))));
    let start =
        |behavior, argument, handle| ok(program.start(PAGES, [behavior as u64, argument], handle));

    // Il budget torna disponibile a ogni fine, altrimenti si esaurirebbe.
    for code in 0..30 {
        let child = start(Behavior::Normal, code, None);
        assert!(
            wait_outcome(&child) == Outcome::Exited(code as u32),
            "esito errato"
        );
    }
    assert!(
        wait_outcome(&start(Behavior::Halt, 0, None)) == Outcome::Failed(arch::HALT_ERROR),
        "errore non riconosciuto"
    );

    // Un processo attivo non ha esito; chi non ha il diritto non può fermarlo.
    let child = start(Behavior::Spin, 0, None);
    assert!(ok(child.outcome()).is_none(), "esito prematuro");
    let observer = Process(ok(child.0.duplicate(Rights::WAIT)));
    expect(observer.stop(), CallError::Rights);
    expect(wait(&[&observer.0], NOW), CallError::TimedOut);
    ok(child.stop());
    assert!(
        wait_outcome(&observer) == Outcome::Stopped,
        "processo non fermato"
    );
    ok(child.stop());

    check_usage(&program);
    check_descendants(&program);
    check_memory_watch(&program);
    check_heap();

    // Comunicazione con un programma avviato.
    let [near, far] = ok(Channel::pair());
    let child = start(Behavior::Serve, 0, Some(far.0));
    let mut request = text(b"abc");
    request.kind = REQUEST;
    ok(near.send(&mut request, None));
    let mut buffer = [0; 3];
    ok(near.receive(&mut buffer, None));
    assert!(buffer == *b"cba", "risposta errata");
    drop(near);
    assert!(wait_outcome(&child) == Outcome::Exited(0), "esito errato");

    // Le pagine sono solo quelle ricevute.
    let children: [Option<Process>; 16] =
        core::array::from_fn(|_| program.start(PAGES, [Behavior::Spin as u64, 0], None).ok());
    let count = children.iter().flatten().count();
    assert!(count == 5, "budget non rispettato");
    expect(program.start(PAGES, [0; 2], None), CallError::Memory);
    for child in children.iter().flatten() {
        ok(child.stop());
    }
    for child in children.iter().flatten() {
        wait_outcome(child);
    }
    for pages in [0, 1, 20, u64::MAX] {
        // Un avvio rifiutato non consuma l'handle.
        let event = ok(Event::new());
        expect(program.start(pages, [0; 2], None), CallError::Memory);
        ok(event.signal());
    }

    refuse_bad_requests(&program);
    grant_priority(&program);
    create_program();
    place_memory(&program);

    // Lo stack ha la dimensione chiesta, che conta tra le pagine del processo.
    // Ogni passo ne usa fino al triplo di quanto conta.
    const STACK: u64 = 64 * 1024;
    let start = |pages, stack_pages| {
        let launch = Launch {
            pages,
            stack_pages,
            arguments: [Behavior::UseStack as u64, STACK],
            ..Launch::ORDINARY
        };
        program.start_with(&launch, None)
    };
    let large = ok(start(PAGES + 64, 64));
    assert!(wait_outcome(&large) == Outcome::Exited(0), "stack scarso");
    let default = ok(start(PAGES, 0));
    let overflowed = matches!(wait_outcome(&default), Outcome::Failed(_));
    assert!(overflowed, "stack illimitato");
    expect(start(PAGES, PAGES as u32), CallError::Memory);

    // Un programma si può concedere e revocare.
    let copy = Program(ok(program.0.duplicate(Rights::START)));
    let child = ok(copy.start(PAGES, [Behavior::Normal as u64, 5], None));
    ok(program.0.revoke_derived());
    expect(copy.start(PAGES, [0; 2], None), CallError::Revoked);
    // La revoca riguarda gli avvii futuri.
    assert!(wait_outcome(&child) == Outcome::Exited(5), "esito errato");
}

/// Memoria a indirizzi scelti: solo per chi è stato avviato apposta.
fn place_memory(program: &Program) {
    placed::expect_refusal();
    let start = |argument, can_place| {
        let launch = Launch {
            pages: PAGES,
            arguments: [Behavior::PlaceMemory as u64, argument],
            can_place,
            ..Launch::ORDINARY
        };
        wait_outcome(&ok(program.start_with(&launch, None)))
    };
    assert!(start(0, true) == Outcome::Exited(0), "memoria non gestita");
    assert!(start(0, false) != Outcome::Exited(0), "memoria concessa");
    for (misuse, exception) in [
        (placed::REACH_HIDDEN, arch::MEMORY_ERROR),
        (placed::WRITE_CODE, arch::MEMORY_ERROR),
        (placed::EXECUTE_DATA, arch::EXECUTION_ERROR),
        (placed::CALL_UNHANDLED, arch::CALL_ERROR),
        (placed::RESUME_NOWHERE, arch::calls::RESUME_ERROR),
        (placed::USE_TOO_MUCH, arch::MEMORY_ERROR),
    ] {
        let outcome = start(misuse, true);
        assert!(outcome == Outcome::Failed(exception), "uso non fermato");
    }

    let launch = Launch {
        pages: 4 * PAGES,
        arguments: [Behavior::PlaceMemory as u64, placed::CHANGE_TOGETHER],
        can_place: true,
        ..Launch::ORDINARY
    };
    let process = ok(program.start_with(&launch, None));
    assert!(wait_outcome(&process) == Outcome::Exited(0), "zone errate");

    // Copia chi può scegliere gli indirizzi, non questo processo.
    expect(start_copy(program), CallError::Rights);
    let launch = Launch {
        pages: 4 * PAGES,
        arguments: [Behavior::PlaceMemory as u64, placed::COPY],
        can_place: true,
        ..Launch::ORDINARY
    };
    let copy = ok(program.0.duplicate(Rights::START | Rights::TRANSFER));
    let process = ok(program.start_with(&launch, Some(copy)));
    assert!(wait_outcome(&process) == Outcome::Exited(0), "copia errata");
}

fn start_copy(program: &Program) -> Result<Process, CallError> {
    let launch = Launch {
        pages: PAGES,
        arguments: [Behavior::PlaceMemory as u64, placed::CHECK_COPY],
        copy_placed: true,
        ..Launch::ORDINARY
    };
    program.start_with(&launch, None)
}

pub(crate) fn copy_placed(program: u64) {
    let Some(program) = Handle::from_raw(program).map(Program) else {
        panic!("programma assente");
    };
    placed::copy_to(|| wait_outcome(&ok(start_copy(&program))));
}

const SMALL_PROGRAM: usize = 120 + arch::EXIT_CODE.len();

/// Programma completo: intestazione ELF, un segmento e poche istruzioni che escono con il codice 9.
fn small_program() -> [u8; SMALL_PROGRAM] {
    let mut file = [0; SMALL_PROGRAM];
    file[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    for (offset, value) in [
        (16, 3_u16),
        (18, arch::MACHINE),
        (54, 56),
        (56, 1),
        // Segmento da caricare, che si può leggere ed eseguire.
        (64, 1),
        (68, 5),
        (24, 120),
        (32, 64),
        (96, SMALL_PROGRAM as u16),
        (104, SMALL_PROGRAM as u16),
    ] {
        file[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    file[120..].copy_from_slice(&arch::EXIT_CODE);
    file
}

fn create_program() {
    let mut file = small_program();
    let program = ok(Program::from_file(&file));
    // Il kernel ne ha una copia.
    file[120..].fill(0xcc);
    let child = ok(program.start(PAGES, [0; 2], None));
    assert!(wait_outcome(&child) == Outcome::Exited(9), "esito errato");
    file[0] = 0;
    expect(Program::from_file(&file), CallError::Program);
    expect(
        Program::from_file(&small_program()[..100]),
        CallError::Program,
    );
    expect(Program::from_file(&[]), CallError::Size);
    for (address, length, error) in [
        (0, 100, CallError::Address),
        (u64::MAX - 7, 100, CallError::Address),
        (4096, u64::MAX, CallError::Size),
        // Più pagine di quelle del processo.
        (4096, 8 << 20, CallError::Memory),
    ] {
        expect(raw(Call::CreateProgram, [address, length, 0]), error);
    }
}

fn refuse_bad_requests(program: &Program) {
    let number = program.0.raw();
    let event = ok(Event::new());
    for address in [0, 1 << 47, u64::MAX - 7] {
        expect(raw(Call::Start, [number, address, 0]), CallError::Address);
    }
    let fixed = ok(event.0.duplicate(Rights::SIGNAL));
    for (words, error) in [
        ([1, PAGES, 0, 0, 0, 0, 0], CallError::Version),
        ([3, PAGES, 0, 0, 0, 0, 0], CallError::Version),
        ([2 | 2049 << 32, PAGES, 0, 0, 0, 0, 0], CallError::Argument),
        ([2, PAGES, 0, 0, number, 0, 0], CallError::Argument),
        ([2, PAGES, 0, 0, 12345, 0, 0], CallError::Handle),
        ([2, PAGES, 0, 0, fixed.raw(), 0, 0], CallError::Rights),
        // Urgenza e opzioni sconosciute.
        ([2, PAGES, 0, 0, 0, 0, 5], CallError::Argument),
        ([2, PAGES, 0, 0, 0, 0, 2 << 32], CallError::Argument),
    ] {
        let address = ptr::from_ref(&words).addr() as u64;
        expect(raw(Call::Start, [number, address, 0]), error);
    }
    let words = [2, PAGES, 0, 0, 0, 0, 0_u64];
    let address = ptr::from_ref(&words).addr() as u64;
    expect(raw(Call::Start, [0, address, 0]), CallError::Handle);
    expect(
        raw(Call::Start, [event.0.raw(), address, 0]),
        CallError::Rights,
    );
    for call in [Call::Stop, Call::GetOutcome] {
        for number in [0, 12345, u64::MAX] {
            expect(raw(call, [number, 0, 0]), CallError::Handle);
        }
    }
    expect(raw(Call::Stop, [event.0.raw(), 0, 0]), CallError::Rights);
    expect(
        raw(Call::GetOutcome, [event.0.raw(), 0, 0]),
        CallError::Handle,
    );
}

fn start_with_priority(
    program: &Program,
    behavior: Behavior,
    priority: Priority,
    handle: Option<Handle>,
) -> Result<Process, CallError> {
    let launch = Launch {
        pages: PAGES,
        arguments: [behavior as u64, 0],
        limits: Limits {
            priority,
            ..Limits::NONE
        },
        ..Launch::ORDINARY
    };
    program.start_with(&launch, handle)
}

/// Il permesso di assegnare il tempo reale vale solo per chi lo riceve espressamente.
fn grant_priority(program: &Program) {
    for priority in [Priority::Realtime, Priority::Supervisor] {
        let child = start_with_priority(program, Behavior::Normal, priority, None);
        assert!(
            wait_outcome(&ok(child)) == Outcome::Exited(0),
            "esito errato"
        );
    }
    for priority in [
        Priority::Inherited,
        Priority::Background,
        Priority::Idle,
        Priority::Realtime,
    ] {
        let copy = ok(program.0.duplicate(Rights::START | Rights::TRANSFER));
        let child = start_with_priority(program, Behavior::AskPriority, priority, Some(copy));
        assert!(
            wait_outcome(&ok(child)) == Outcome::Exited(0),
            "priorità non concessa ottenuta"
        );
    }
}

pub(crate) fn ask_priority(handle: u64) {
    let Some(program) = Handle::from_raw(handle).map(Program) else {
        panic!("programma assente");
    };
    for priority in [Priority::Realtime, Priority::Supervisor] {
        expect(
            start_with_priority(&program, Behavior::Normal, priority, None),
            CallError::Rights,
        );
    }
}

/// Come un ambiente di sviluppo durante una compilazione: lavora con un thread, insieme a `count` programmi che ha avviato.
pub(crate) fn spin_with_programs(handle: u64, count: u64) {
    let owner = channel(handle);
    let program = Program(one_handle(ok(owner.receive(&mut [], None))));
    let children: Vec<_> = (0..count)
        .map(|_| ok(program.start(PAGES, [Behavior::Spin as u64, 0], None)))
        .collect();
    crate::threads::start_work();
    ok(owner.receive(&mut [], None));
    for child in children {
        ok(child.stop());
        wait_outcome(&child);
    }
}

/// Un discendente che lavora per sempre: gli antenati, tranne chi lo ha chiesto, sono già finiti.
pub(crate) fn descend(handle: u64, depth: u64) {
    let program = Program(match Handle::from_raw(handle) {
        Some(handle) => handle,
        None => panic!("programma assente"),
    });
    // Chi lo ha avviato finisce, e restituisce le proprie pagine.
    ok(nova_rt::sleep(Duration::from_millis(20)));
    if depth > 0 {
        start_descending(&program, depth - 1);
        return;
    }
    loop {
        // Fermato in qualsiasi momento, anche mentre ne avvia uno.
        let child = ok(program.start(PAGES, [Behavior::Spin as u64, 0], None));
        ok(nova_rt::sleep(Duration::from_millis(1)));
        ok(child.stop());
        wait_outcome(&child);
    }
}

fn start_descending(program: &Program, depth: u64) -> Process {
    let launch = Launch {
        // Con un limite proprio, i programmi che ha avviato non ne avrebbero altre dopo la sua fine.
        pages: u64::MAX,
        share_pages: true,
        arguments: [Behavior::Descend as u64, depth],
        ..Launch::ORDINARY
    };
    let copy = ok(program
        .0
        .duplicate(Rights::START | Rights::TRANSFER | Rights::DUPLICATE));
    ok(program.start_with(&launch, Some(copy)))
}

/// Fermare un programma finito ferma quelli che ha avviato, e nessun altro.
fn check_descendants(program: &Program) {
    let other = ok(program.start(PAGES, [Behavior::Spin as u64, 0], None));
    let before = ok(own_usage()).pages;
    let child = start_descending(program, 2);
    assert!(wait_outcome(&child) == Outcome::Exited(0), "esito errato");
    ok(nova_rt::sleep(Duration::from_millis(200)));
    // Da solo è già finito: gli altri lavorano ancora.
    ok(child.stop());
    ok(nova_rt::sleep(Duration::from_millis(50)));
    assert!(ok(own_usage()).pages > before, "discendenti finiti da soli");
    expect(raw(Call::Stop, [child.0.raw(), 2, 0]), CallError::Argument);
    ok(child.stop_all());
    let is_free = (0..200).any(|_| {
        ok(nova_rt::sleep(Duration::from_millis(5)));
        ok(own_usage()).pages == before
    });
    assert!(is_free, "discendenti ancora attivi");
    assert!(
        ok(other.outcome()).is_none(),
        "fermato un programma estraneo"
    );
    ok(other.stop());
    wait_outcome(&other);
}

/// Avvia programmi che ne avviano altri, ognuno con limiti molto più ampi di quello di questo, poi
/// thread. In tutto non devono superare `limit`.
pub(crate) fn multiply(handle: u64, limit: u64) {
    let owner = channel(handle);
    let program = Program(one_handle(ok(owner.receive(&mut [], None))));
    let launch = Launch {
        pages: PAGES,
        arguments: [Behavior::Wait as u64, 0],
        limits: Limits {
            threads: 1000,
            ..Limits::NONE
        },
        ..Launch::ORDINARY
    };
    let children: [Process; 8] = core::array::from_fn(|_| ok(program.start_with(&launch, None)));
    // Il primo thread è quello in corso.
    let threads = crate::threads::start_all();
    assert!(
        1 + children.len() + threads == limit as usize,
        "limite errato"
    );
    expect(program.start_with(&launch, None), CallError::Limit);
    ok(owner.send(&mut text(&[]), None));
    ok(owner.receive(&mut [], None));

    // Un posto liberato si può usare di nuovo.
    for child in children {
        ok(child.stop());
        wait_outcome(&child);
        let next = Launch {
            arguments: [Behavior::Normal as u64, 3],
            limits: Limits {
                priority: Priority::Idle,
                ..Limits::NONE
            },
            ..launch
        };
        let next = ok(program.start_with(&next, None));
        assert!(wait_outcome(&next) == Outcome::Exited(3), "esito errato");
    }
}
