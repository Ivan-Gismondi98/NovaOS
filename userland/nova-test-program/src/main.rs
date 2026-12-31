//! Programma di prova per l'isolamento dei processi.
//!
//! Il kernel lo avvia più volte, ogni volta con un comportamento diverso. Quelli ostili tentano
//! un'operazione vietata: se riesce, il programma esce con [`NOT_STOPPED`] e la prova fallisce.

#![no_std]
#![no_main]

extern crate alloc;

mod arch;
mod behavior;
mod confined;
mod devices;
mod disks;
mod drivers;
mod encrypted;
mod external;
mod files;
mod foreign;
mod input;
mod ipc;
mod managed;
mod network;
mod pipes;
mod placed;
mod programs;
mod queues;
mod random_calls;
mod screen;
mod services;
mod serving;
mod shared;
mod sound;
mod terminal;
mod threads;
mod usb;
mod volumes;
mod zones;

use core::hint::{black_box, spin_loop};
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use arch::{
    change_flags, check_registers, execute, hold_registers, run_forbidden_instruction, vectors,
};
use behavior::Behavior;
use nova_rt::{Call, CallError, MAX_LOG};

/// Richiesto da alcune librerie. Finché nessuno lo usa non occupa memoria.
#[global_allocator]
pub(crate) static HEAP: nova_rt::heap::Heap = nova_rt::heap::Heap::new();

const PAGE: usize = 4096;
/// Il kernel non ha fermato un'operazione vietata.
const NOT_STOPPED: u32 = 99;

extern "C" fn start(behavior: u64, argument: u64, handle: u64, leftover: u64) -> ! {
    let Some(behavior) = Behavior::ALL
        .iter()
        .find(|known| **known as u64 == behavior)
    else {
        panic!("comportamento sconosciuto");
    };
    let address = argument as usize;
    match behavior {
        Behavior::Normal => {
            use_every_call();
            nova_rt::exit(argument as u32);
        }
        Behavior::Registers => {
            assert!(leftover == 0, "registri iniziali non azzerati");
            check_registers();
            nova_rt::exit(0);
        }
        Behavior::BadArguments => {
            pass_bad_arguments(argument);
            nova_rt::exit(0);
        }
        Behavior::MemoryLimit => {
            reach_memory_limit();
            nova_rt::exit(0);
        }
        Behavior::ChangeFlags => {
            change_flags();
            nova_rt::exit(0);
        }
        Behavior::Wait => {
            write(map().as_ptr().addr(), 0x5a);
            loop {
                let _ = nova_rt::sleep(Duration::MAX);
            }
        }
        Behavior::Spin => loop {
            spin_loop();
        },
        Behavior::CallForever => loop {
            let _ = nova_rt::now();
        },
        Behavior::Panic => panic!("panic richiesto dalla prova"),
        Behavior::Handles => succeed(ipc::use_handles),
        Behavior::Channels => succeed(ipc::use_channels),
        Behavior::Pipes => succeed(pipes::use_pipes),
        Behavior::Queues => succeed(queues::use_queues),
        Behavior::Confined => succeed(confined::try_to_escape),
        Behavior::LeaveObjects => succeed(ipc::leave_objects),
        Behavior::Serve => succeed(|| ipc::serve(handle)),
        Behavior::Request => succeed(|| ipc::request(handle, argument)),
        Behavior::RequestUnanswered => succeed(|| ipc::request_unanswered(handle)),
        Behavior::RequestAbandoned => succeed(|| ipc::request_abandoned(handle)),
        Behavior::ShareMemory => succeed(|| shared::share(handle)),
        Behavior::UseShared => succeed(|| shared::use_shared(handle)),
        Behavior::ShareImage => succeed(|| shared::share_image(handle)),
        Behavior::ReceiveImage => succeed(|| shared::receive_image(handle)),
        Behavior::MisuseShared => shared::misuse(argument),
        Behavior::AttachMemory => succeed(|| devices::attach_memory(handle, argument == 0)),
        Behavior::StartPrograms => succeed(|| services::start_programs(handle)),
        Behavior::ManageServices => succeed(|| managed::use_manager(handle)),
        Behavior::ManagedService => managed::play(handle, argument),
        Behavior::UseDevice => succeed(|| devices::use_device(handle, argument == 0)),
        Behavior::AbandonDevice => succeed(|| devices::abandon(handle, argument != 0)),
        Behavior::ReachInterruptTable => devices::reach_interrupt_table(handle),
        Behavior::ReachOtherMemory => succeed(|| devices::reach_other_memory(handle, argument)),
        Behavior::ManageDrivers => succeed(|| drivers::manage(handle)),
        Behavior::UseDisks => succeed(|| disks::use_disks(handle)),
        Behavior::UseSataDisks => succeed(|| disks::use_sata_disks(handle)),
        Behavior::UseNetwork => succeed(|| network::use_network(handle)),
        Behavior::UseFirmwareScreen => succeed(|| screen::use_firmware_screen(handle)),
        Behavior::UseInputs => succeed(|| input::use_inputs(handle)),
        Behavior::UsePs2 => succeed(|| input::use_ps2(handle)),
        Behavior::UseUsb => succeed(|| usb::use_usb(handle)),
        Behavior::UseUsbDisks => succeed(|| usb::use_usb_disks(handle)),
        Behavior::UseExternalDisks => succeed(|| external::use_external_disks(handle)),
        Behavior::UseScreens => succeed(|| screen::use_screens(handle)),
        Behavior::UseSound => succeed(|| sound::use_sound(handle)),
        Behavior::UseUsbSound => succeed(|| sound::use_usb_sound(handle)),
        Behavior::PlaceMemory => {
            match argument {
                placed::COPY => services::copy_placed(handle),
                _ => placed::use_placed(argument),
            }
            let must_return = matches!(
                argument,
                0 | placed::CHECK_COPY | placed::COPY | placed::CHANGE_TOGETHER
            );
            nova_rt::exit(if must_return { 0 } else { NOT_STOPPED });
        }
        Behavior::UseFiles => succeed(|| files::use_files(handle)),
        Behavior::UseEncryptedVolume => succeed(|| encrypted::use_encrypted_volume(handle)),
        Behavior::UseVolumes => succeed(|| volumes::use_volumes(handle)),
        Behavior::FaultyStorage => volumes::fail_at_first_client(handle),
        Behavior::UsePrograms => succeed(|| programs::use_programs(handle)),
        Behavior::UseShell => succeed(|| programs::use_shell(handle)),
        Behavior::DrawInterface => succeed(|| programs::draw_interface(handle)),
        Behavior::RunLinux => succeed(|| programs::run_linux(handle)),
        Behavior::RunLinuxSignals => succeed(|| programs::run_linux_signals(handle)),
        Behavior::RunLinuxNetwork => succeed(|| programs::run_linux_network(handle)),
        Behavior::RunLinuxTerminal => succeed(|| terminal::run_linux_terminal(handle)),
        Behavior::RunLinuxShell => succeed(|| programs::run_linux_shell(handle)),
        Behavior::RunLinuxDynamic => succeed(|| programs::run_linux_dynamic(handle)),
        Behavior::RunLinuxThreads => succeed(|| programs::run_linux_threads(handle)),
        Behavior::UseThreads => succeed(threads::use_threads),
        Behavior::EndWithThreads => threads::end(argument),
        Behavior::SpinThreads => threads::spin(argument),
        Behavior::SpinWithPrograms => {
            succeed(|| services::spin_with_programs(handle, argument));
        }
        Behavior::Descend => succeed(|| services::descend(handle, argument)),
        Behavior::Multiply => succeed(|| services::multiply(handle, argument)),
        Behavior::RandomCalls => succeed(|| random_calls::run(handle, argument)),
        Behavior::HoldRegisters => hold_registers(argument),
        Behavior::MeasureCalls => succeed(measure_calls),
        Behavior::MeasureMessages => succeed(|| ipc::measure(handle)),
        Behavior::UseStack => succeed(|| use_stack(argument)),
        Behavior::KeepVectors => succeed(|| vectors::keep(argument)),
        Behavior::AskPriority => succeed(|| services::ask_priority(handle)),
        Behavior::FaultyDriver => drivers::run_faulty(handle, argument),
        Behavior::FindLostDevice => succeed(|| devices::find_lost(handle)),
        Behavior::OverflowStack => {
            overflow(0);
        }
        Behavior::ReadAddress => {
            read(address);
        }
        Behavior::WriteAddress => write(address, 1),
        Behavior::ExecuteAddress => execute(address),
        Behavior::WriteCode => write(start as *const () as usize, 0xc3),
        Behavior::WriteConstant => {
            static CONSTANT: [u8; 4] = [1, 2, 3, 4];
            write(CONSTANT.as_ptr().addr(), 9);
        }
        Behavior::ExecuteStack => {
            let code = [0xc3_u8; 16];
            execute(black_box(&code).as_ptr().addr());
        }
        Behavior::ExecuteMapped => {
            let page = map().as_ptr().addr();
            write(page, 0xc3);
            execute(page);
        }
        Behavior::ReadUnmapped => {
            let page = map();
            write(page.as_ptr().addr(), 1);
            // SAFETY: la lettura successiva è proprio l'errore da provare.
            let result = unsafe { nova_rt::unmap(page, PAGE) };
            assert!(result == Ok(()), "memoria non restituita");
            read(page.as_ptr().addr());
        }
        Behavior::Halt
        | Behavior::DisableInterrupts
        | Behavior::ReadPort
        | Behavior::ReadControlRegister
        | Behavior::ReadModelRegister
        | Behavior::FastCall
        | Behavior::RaiseTimer
        | Behavior::RaiseDoubleFault
        | Behavior::Breakpoint
        | Behavior::SingleStep
        | Behavior::LeaveUserMemory
        | Behavior::CalculationError
        | Behavior::ExtendedRegisters
        | Behavior::WideRegisters => run_forbidden_instruction(*behavior),
    }
    nova_rt::exit(NOT_STOPPED)
}

/// Tempo medio della chiamata più semplice: quasi tutto è il passaggio al kernel e ritorno.
fn measure_calls() {
    const COUNT: u32 = 50_000;
    let started = nova_rt::now();
    for _ in 0..COUNT {
        // SAFETY: il kernel rifiuta il numero senza usare la memoria.
        let _ = unsafe { nova_rt::call(u64::MAX, [0; 3]) };
    }
    report("Chiamata", nova_rt::now() - started, COUNT);
}

fn report(name: &str, total: Duration, count: u32) {
    let _ = nova_rt::log_format(format_args!(
        "{name}: {} ns",
        total.as_nanos() / u128::from(count)
    ));
}

/// Esegue una prova che si interrompe da sola in caso di errore.
fn succeed(test: impl FnOnce()) -> ! {
    test();
    nova_rt::exit(0)
}

fn read(address: usize) -> u8 {
    // SAFETY: l'indirizzo è valido oppure il kernel deve fermare il programma.
    unsafe { ptr::with_exposed_provenance::<u8>(address).read_volatile() }
}

fn write(address: usize, value: u8) {
    // SAFETY: come in `read`.
    unsafe { ptr::with_exposed_provenance_mut::<u8>(address).write_volatile(value) }
}

#[inline(never)]
fn overflow(depth: u64) -> u64 {
    let frame = black_box([depth; 64]);
    if depth == u64::MAX {
        return 0;
    }
    overflow(depth + 1) + frame[1]
}

/// Usa almeno i byte di stack indicati.
fn use_stack(bytes: u64) {
    #[inline(never)]
    fn descend(remaining: u64) -> u64 {
        let frame = black_box([remaining; 64]);
        match remaining.checked_sub(size_of_val(&frame) as u64) {
            Some(remaining) => descend(remaining) + frame[1],
            None => 0,
        }
    }
    black_box(descend(bytes));
}

fn map() -> ptr::NonNull<u8> {
    match nova_rt::map(PAGE) {
        Ok(page) => page,
        Err(_) => panic!("memoria non assegnata"),
    }
}

fn use_every_call() {
    // Verifica anche dati iniziali, dati azzerati e correzione degli indirizzi.
    static COUNTER: AtomicU64 = AtomicU64::new(41);
    static EMPTY: AtomicU64 = AtomicU64::new(0);
    static NAMES: [&str; 2] = ["Programma avviato", "Programma in chiusura"];
    assert!(COUNTER.fetch_add(1, Ordering::Relaxed) == 41, "dati errati");
    assert!(EMPTY.fetch_add(1, Ordering::Relaxed) == 0, "dati non zero");

    let names = black_box(&NAMES);
    assert!(nova_rt::log(names[0]) == Ok(()), "messaggio rifiutato");
    for _ in 0..20 {
        let length = 3 * PAGE;
        let Ok(start) = nova_rt::map(length) else {
            panic!("memoria non assegnata");
        };
        let address = start.as_ptr().addr();
        for offset in (0..length).step_by(64) {
            assert!(read(address + offset) == 0, "memoria non azzerata");
            write(address + offset, 0xa5);
        }
        nova_rt::yield_now();
        assert!(read(address + length - 64) == 0xa5, "memoria alterata");
        // SAFETY: la memoria non viene più usata.
        let result = unsafe { nova_rt::unmap(start, length) };
        assert!(result == Ok(()), "memoria non restituita");
    }
    let before = nova_rt::now();
    let pause = Duration::from_millis(2);
    assert!(nova_rt::sleep(pause) == Ok(()), "attesa rifiutata");
    assert!(nova_rt::now() - before >= pause, "attesa troppo breve");
    assert!(nova_rt::log(names[1]) == Ok(()), "messaggio rifiutato");
}

/// `kernel` è un indirizzo che il kernel usa davvero, quindi leggibile per lui.
fn pass_bad_arguments(kernel: u64) {
    let expect = |call: u64, first: u64, second: u64, error: CallError| {
        // SAFETY: gli argomenti sono errati, quindi il kernel non deve togliere memoria.
        let result = unsafe { nova_rt::call(call, [first, second, u64::MAX]) };
        if result != Err(error) {
            let _ = nova_rt::log("argomento errato accettato");
            nova_rt::exit(call as u32 + 1);
        }
    };
    const HIGHEST: u64 = u64::MAX - 0xfff;
    const PAGE: u64 = self::PAGE as u64;
    let page = map().as_ptr().addr() as u64;

    let first_unused = (0..)
        .find(|number| Call::from_number(*number).is_none())
        .unwrap_or(u64::MAX);
    for number in [first_unused, 0x100, 1 << 32, u64::MAX] {
        expect(number, 0, 0, CallError::UnknownCall);
    }
    let log = Call::Log as u64;
    for address in [0, 1, kernel, HIGHEST, u64::MAX, 0x7fff_ffff_f000, 1 << 47] {
        expect(log, address, 16, CallError::Address);
    }
    // La prima parte è valida, la seconda no.
    expect(log, page + PAGE - 8, 16, CallError::Address);
    for length in [MAX_LOG as u64 + 1, 1 << 32, u64::MAX] {
        expect(log, page, length, CallError::Argument);
    }
    // La pagina contiene zeri, che sono caratteri di controllo.
    expect(log, page, 1, CallError::Argument);
    write(page as usize, 0xff);
    expect(log, page, 1, CallError::Argument);

    for length in [0, 1, PAGE + 1, u64::MAX] {
        expect(Call::Map as u64, length, 0, CallError::Argument);
    }
    for length in [1 << 40, 1 << 63, HIGHEST] {
        expect(Call::Map as u64, length, 0, CallError::Memory);
    }

    let unmap = Call::Unmap as u64;
    let code = start as *const () as u64 & !(PAGE - 1);
    for address in [0, code, kernel, HIGHEST, page + 1, page + PAGE, page - PAGE] {
        expect(unmap, address, PAGE, CallError::Address);
    }
    for length in [0, 1, 2 * PAGE, 1 << 63, HIGHEST, u64::MAX] {
        expect(unmap, page, length, CallError::Address);
    }
    // Dopo tutti i rifiuti la pagina è ancora utilizzabile e si può restituire una sola volta.
    assert!(read(page as usize) == 0xff, "pagina persa");
    // SAFETY: la pagina non viene più usata.
    let result = unsafe { nova_rt::call(unmap, [page, PAGE, 0]) };
    assert!(result == Ok(0), "pagina non restituita");
    expect(unmap, page, PAGE, CallError::Address);
}

fn reach_memory_limit() {
    const ATTEMPTS: usize = 100_000;
    let mut last = None;
    let count = (0..ATTEMPTS)
        .take_while(|_| match nova_rt::map(PAGE) {
            Ok(page) => {
                last = Some(page);
                true
            }
            Err(error) => {
                assert!(error == CallError::Memory, "errore inatteso");
                false
            }
        })
        .count();
    assert!(count > 0 && count < ATTEMPTS, "limite assente");
    // Una richiesta riuscita solo in parte non deve lasciare pagine assegnate.
    let Some(page) = last else {
        panic!("nessuna pagina");
    };
    for _ in 0..3 {
        // SAFETY: nessuno usa la pagina.
        let result = unsafe { nova_rt::unmap(page, PAGE) };
        assert!(result == Ok(()), "pagina non restituita");
        assert!(
            nova_rt::map(2 * PAGE) == Err(CallError::Memory),
            "limite superato"
        );
        assert!(nova_rt::map(PAGE) == Ok(page), "pagina persa");
    }
}
