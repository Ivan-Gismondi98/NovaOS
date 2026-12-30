//! Prove di uso diretto di un dispositivo: il generatore di numeri casuali virtuale.

use core::time::Duration;

use nova_rt::device::{Control, Device, DeviceMemory};
use nova_rt::ipc::{Event, Handle, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::{Call, CallError, MEMORY_BLOCK, Rights};
use nova_virtio::{Buffer, Layout, Notifier, QUEUE_BYTES, Queue, Registers, Transport};

use crate::ipc::{expect, ok, raw};
use crate::shared::IMAGE;
use crate::{PAGE, read};

const LIMIT: Option<Duration> = Some(Duration::from_secs(5));
const QUEUE_SIZE: u16 = 8;

/// Generatore pronto a ricevere richieste.
struct Generator {
    queue: Queue,
    notifier: Notifier,
    interrupt: Event,
    buffer: DeviceMemory,
}

fn device(handle: u64) -> Device {
    match Handle::from_raw(handle) {
        Some(handle) => Device(handle),
        None => panic!("dispositivo assente"),
    }
}

impl Generator {
    fn start(control: &Control) -> Self {
        Self::start_after(control, true)
    }

    /// Senza `is_reset` il kernel non ha potuto ripristinare il dispositivo: lo fa `Transport::start`.
    fn start_after(control: &Control, is_reset: bool) -> Self {
        let layout = ok(Layout::find(|offset| control.read_configuration(offset)));
        let Some(layout) = layout else {
            panic!("dispositivo non VirtIO");
        };
        let transport = Transport::new(&layout, |region| {
            let (start, length) = control.map_registers(region).ok()?;
            // SAFETY: i registri restano accessibili fino alla fine del programma.
            Some(unsafe { Registers::new(start, length) })
        });
        let Ok(transport) = transport else {
            panic!("registri non accessibili");
        };
        // Il programma precedente può averlo lasciato a metà di una richiesta.
        assert!(
            transport.is_initial() == is_reset,
            "ripristino diverso dal previsto"
        );
        assert!(transport.start(0) == Ok(0), "dispositivo non pronto");
        let memory = ok(control.map_memory(QUEUE_BYTES));
        // SAFETY: come sopra; nessun altro usa la memoria.
        let registers = unsafe { Registers::new(memory.start, memory.length) };
        let queue = Queue::new(registers, memory.address, QUEUE_SIZE);
        let interrupt = ok(control.connect_interrupt(0));
        let Ok(notifier) = transport.add_queue(0, &queue, 0) else {
            panic!("coda rifiutata");
        };
        transport.finish();
        Self {
            queue,
            notifier,
            interrupt,
            buffer: ok(control.map_memory(4 * PAGE)),
        }
    }

    fn request(&mut self, length: usize) {
        let buffer = Buffer {
            address: self.buffer.address,
            length: length as u32,
            writable: true,
        };
        // SAFETY: `buffer` si legge solo dopo la risposta e senza riferimenti.
        let token = unsafe { self.queue.submit(&[buffer]) };
        assert!(token.is_some(), "coda piena");
        self.notifier.notify();
    }

    /// Attende la risposta e ne restituisce la lunghezza.
    fn complete(&mut self) -> usize {
        loop {
            match self.queue.complete() {
                Ok(Some(completed)) => return completed.length as usize,
                Ok(None) => {}
                Err(_) => panic!("risposta incoerente"),
            }
            ok(wait(&[&self.interrupt.0], LIMIT));
        }
    }
}

/// Usa il dispositivo e controlla ciò che il kernel deve rifiutare.
pub(crate) fn use_device(handle: u64, is_reset: bool) {
    let device = device(handle);
    let identity = ok(device.read_configuration(0));
    assert!(identity as u16 == nova_virtio::VENDOR, "altro dispositivo");
    for offset in [1, 2, 4096, u64::MAX - 3] {
        let arguments = [device.0.raw(), offset, 0];
        expect(raw(Call::ReadConfiguration, arguments), CallError::Argument);
    }

    // Senza il diritto di usare la memoria non si ottengono nemmeno gli interrupt.
    let limited = Device(ok(device.0.duplicate(Rights::OPEN)));
    let control = ok(limited.open());
    expect(device.open(), CallError::Busy);
    expect(control.map_memory(PAGE), CallError::Rights);
    expect(control.connect_interrupt(0), CallError::Rights);
    drop(control);
    let unusable = Device(ok(device.0.duplicate(Rights::TRANSFER)));
    expect(unusable.open(), CallError::Rights);

    let control = ok(device.open());
    expect(device.open(), CallError::Busy);
    expect(control.0.duplicate(Rights::NONE), CallError::Rights);
    refuse_bad_requests(&control);
    // Ne avrebbe ancora i registri.
    expect(nova_rt::process::confine(), CallError::Busy);

    let mut generator = Generator::start_after(&control, is_reset);
    expect(control.connect_interrupt(0), CallError::Busy);
    let start = generator.buffer.start.as_ptr().addr();
    let mut previous = [0; 32];
    for round in 0..50 {
        let length = 32 + round;
        generator.request(length);
        // Il dispositivo può fornire meno byte di quelli richiesti, ma almeno uno.
        let received = generator.complete();
        assert!((1..=length).contains(&received), "lunghezza errata");
        let mut data = [0; 32];
        for (index, byte) in data.iter_mut().enumerate().take(received) {
            *byte = read(start + index);
        }
        assert!(received < 16 || data != previous, "dati ripetuti");
        previous = data;
    }

    // La memoria condivisa vale come memoria del programma, ma non si può restituire a parte.
    let address = start as u64;
    ok(raw(Call::Log, [address, 0, 0]));
    expect(
        raw(Call::Unmap, [address, PAGE as u64, 0]),
        CallError::Address,
    );
    // Chiudere l'handle non basta: il programma vede ancora registri e memoria.
    drop(control);
    expect(device.open(), CallError::Busy);
    generator.request(64);
    generator.complete();
    let _ = nova_rt::log("Dispositivo provato");
}

fn refuse_bad_requests(control: &Control) {
    let number = control.0.raw();
    let mut value = 0_u64;
    let target = core::ptr::from_mut(&mut value).addr() as u64;
    for region in [2, 6, 1 << 32, u64::MAX] {
        let result = raw(Call::MapRegisters, [number, region, target]);
        expect(result, CallError::Argument);
    }
    for length in [0, 1, 4097, 8 << 20, u64::MAX] {
        let result = raw(Call::MapDeviceMemory, [number, length, target]);
        expect(result, CallError::Argument);
    }
    // Più memoria di quella concessa al processo.
    let result = raw(Call::MapDeviceMemory, [number, 2 << 20, target]);
    expect(result, CallError::Memory);
    for index in [2048, u64::MAX] {
        let result = raw(Call::ConnectInterrupt, [number, index, 0]);
        expect(result, CallError::Argument);
    }
    for address in [0, 1 << 47, u64::MAX] {
        for call in [Call::MapRegisters, Call::MapDeviceMemory] {
            expect(raw(call, [number, 4, address]), CallError::Address);
        }
    }

    // Il kernel non deve leggere o scrivere i registri per conto del programma.
    let (registers, length) = ok(control.map_registers(4));
    assert!(length >= PAGE, "regione troppo corta");
    let registers = registers.as_ptr().addr() as u64;
    expect(raw(Call::Log, [registers, 8, 0]), CallError::Address);
    expect(
        raw(Call::CreateChannel, [registers, 0, 0]),
        CallError::Address,
    );
    expect(
        raw(Call::Unmap, [registers, PAGE as u64, 0]),
        CallError::Address,
    );

    let event = ok(Event::new());
    for call in [
        Call::MapRegisters,
        Call::MapDeviceMemory,
        Call::ConnectInterrupt,
        Call::ReadConfiguration,
        Call::OpenDevice,
    ] {
        let number = event.0.raw();
        let result = raw(call, [number, 0, target]);
        let error = if call == Call::OpenDevice {
            CallError::Rights
        } else {
            CallError::Handle
        };
        expect(result, error);
        expect(raw(call, [12345, 0, target]), CallError::Handle);
    }
}

/// Lascia richieste in corso: il kernel deve fermare il dispositivo prima di riusare la memoria. Con
/// `wait_forever` attende di essere fermato, altrimenti termina subito.
pub(crate) fn abandon(handle: u64, wait_forever: bool) {
    let device = device(handle);
    let control = ok(device.open());
    let mut generator = Generator::start(&control);
    for _ in 0..QUEUE_SIZE {
        generator.request(4 * PAGE);
    }
    if wait_forever {
        loop {
            let _ = nova_rt::sleep(Duration::MAX);
        }
    }
}

/// Tenta di raggiungere la tabella degli interrupt, che resta riservata al kernel.
pub(crate) fn reach_interrupt_table(handle: u64) {
    let control = ok(device(handle).open());
    let (registers, _) = ok(control.map_registers(1));
    let _ = nova_rt::log("Tabella degli interrupt da raggiungere");
    read(registers.as_ptr().addr());
}

/// Il dispositivo non deve riuscire a scrivere a `address`. Lo controlla il kernel.
pub(crate) fn reach_other_memory(handle: u64, address: u64) {
    let control = ok(device(handle).open());
    let mut generator = Generator::start(&control);
    generator.request(64);
    generator.complete();
    generator.buffer.address = address;
    generator.request(64);
    // Il dispositivo può dichiarare conclusa la richiesta: gli accessi vietati si perdono.
    let _ = wait(&[&generator.interrupt.0], Some(Duration::from_millis(200)));
}

/// Il dispositivo usa memoria condivisa finché resta collegata, e la scrive solo se è permesso.
pub(crate) fn attach_memory(handle: u64, is_reset: bool) {
    let control = ok(device(handle).open());
    let mut generator = Generator::start_after(&control, is_reset);
    let memory = ok(SharedMemory::new(2 * PAGE));
    let mapping = ok(memory.map(false));
    // Vero se il dispositivo ha scritto in memoria.
    let mut fill = |address: u64| {
        let mut before = [0; 64];
        mapping.read(PAGE - 32, &mut before);
        generator.buffer.address = address + PAGE as u64 - 32;
        generator.request(64);
        let _ = wait(&[&generator.interrupt.0], Some(Duration::from_millis(200)));
        while matches!(generator.queue.complete(), Ok(Some(_))) {}
        let mut after = [0; 64];
        mapping.read(PAGE - 32, &mut after);
        before != after
    };

    let read_only = SharedMemory(ok(memory.0.duplicate(Rights::READ)));
    let address = ok(control.attach(&read_only));
    expect(control.attach(&memory), CallError::Busy);
    assert!(!fill(address), "memoria in sola lettura modificata");
    ok(control.detach(address));
    expect(control.detach(address), CallError::Argument);

    let address = ok(control.attach(&memory));
    assert!(fill(address), "memoria condivisa non scritta");
    ok(control.detach(address));
    assert!(!fill(address), "memoria tolta ancora modificata");

    let event = ok(Event::new());
    for (control, memory, error) in [
        (control.0.raw(), event.0.raw(), CallError::Rights),
        (event.0.raw(), memory.0.raw(), CallError::Handle),
        (control.0.raw(), 12345, CallError::Handle),
    ] {
        expect(raw(Call::AttachMemory, [control, memory, 0]), error);
    }
    // Resta collegata: il kernel la toglie alla fine del programma.
    ok(control.attach(&memory));
    attach_image(&control, &mut generator);
}

/// Un'immagine 4K occupa più blocchi, ciascuno con il proprio indirizzo per il dispositivo.
fn attach_image(control: &Control, generator: &mut Generator) {
    let image = ok(SharedMemory::new(IMAGE));
    let mapping = ok(image.map(false));
    let address = ok(control.attach(&image));
    assert!(ok(control.memory_address(address, 0)) == address);
    // Il dispositivo scrive solo negli ultimi byte di ogni blocco.
    let ends = || {
        let blocks = (MEMORY_BLOCK as usize..IMAGE).step_by(MEMORY_BLOCK as usize);
        blocks.chain([IMAGE]).map(|end| end - 64)
    };
    for start in ends() {
        generator.buffer.address = ok(control.memory_address(address, start));
        generator.request(64);
        generator.complete();
    }
    let mut data = [0; PAGE];
    for page in (0..IMAGE).step_by(PAGE) {
        mapping.read(page, &mut data);
        let (rest, end) = data.split_at(PAGE - 64);
        let is_written = ends().any(|start| start == page + PAGE - 64);
        assert!(rest.iter().all(|byte| *byte == 0), "scrittura altrove");
        assert!(
            end.iter().any(|byte| *byte != 0) == is_written,
            "blocco errato"
        );
    }

    for offset in [IMAGE, usize::MAX] {
        expect(control.memory_address(address, offset), CallError::Argument);
    }
    let other = address + PAGE as u64;
    expect(control.memory_address(other, 0), CallError::Argument);
    ok(control.detach(address));
    expect(control.memory_address(address, 0), CallError::Argument);
    // La memoria tolta non si raggiunge più, nemmeno in mezzo.
    generator.request(64);
    let _ = wait(&[&generator.interrupt.0], Some(Duration::from_millis(200)));
    let mut after = [0; 64];
    mapping.read(IMAGE - 64, &mut after);
    assert!(
        data[PAGE - 64..] == after,
        "memoria tolta ancora modificata"
    );
}

/// Il dispositivo è stato lasciato in uno stato incerto: non deve più essere concesso.
pub(crate) fn find_lost(handle: u64) {
    expect(device(handle).open(), CallError::Closed);
}
