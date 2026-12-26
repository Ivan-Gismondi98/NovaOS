//! Prove di avvio di altri programmi e del gestore dei servizi.

use core::ptr;
use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Message, wait};
use nova_rt::process::{Outcome, Process, Program};
use nova_rt::{Call, CallError, Rights};
use nova_supervision as supervision;

use crate::behavior::Behavior;
use crate::ipc::{NOW, PROTOCOL, REPLY, REQUEST, channel, expect, fail, ok, one_handle, raw, text};

/// Pagine sufficienti a un programma che non chiede memoria.
const PAGES: u64 = 256;

fn wait_outcome(process: &Process) -> Outcome {
    ok(wait(&[&process.0], None));
    match ok(process.outcome()) {
        Some(outcome) => outcome,
        None => panic!("esito assente dopo la fine"),
    }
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
        wait_outcome(&start(Behavior::Halt, 0, None)) == Outcome::Failed(13),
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
    assert!(count == 7, "budget non rispettato");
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
    create_program();

    // Lo stack ha la dimensione chiesta, che conta tra le pagine del processo.
    // Ogni passo ne usa fino al triplo di quanto conta.
    const STACK: u64 = 64 * 1024;
    let start = |pages, stack_pages| {
        program.start_with_stack(pages, stack_pages, [Behavior::UseStack as u64, STACK], None)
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

/// Programma completo: intestazione ELF, un segmento e poche istruzioni che escono con il codice 9.
fn small_program() -> [u8; 131] {
    const CODE: [u8; 11] = [0x31, 0xc0, 0xbf, 9, 0, 0, 0, 0xcd, 0x80, 0x0f, 0x0b];
    let mut file = [0; 131];
    file[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    for (offset, value) in [
        (16, 3_u16),
        (18, 62),
        (54, 56),
        (56, 1),
        // Segmento da caricare, che si può leggere ed eseguire.
        (64, 1),
        (68, 5),
        (24, 120),
        (32, 64),
        (96, 131),
        (104, 131),
    ] {
        file[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    file[120..].copy_from_slice(&CODE);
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
        ([0, PAGES, 0, 0, 0], CallError::Version),
        ([2, PAGES, 0, 0, 0], CallError::Version),
        ([1 | 2049 << 32, PAGES, 0, 0, 0], CallError::Argument),
        ([1, PAGES, 0, 0, number], CallError::Argument),
        ([1, PAGES, 0, 0, 12345], CallError::Handle),
        ([1, PAGES, 0, 0, fixed.raw()], CallError::Rights),
    ] {
        let address = ptr::from_ref(&words).addr() as u64;
        expect(raw(Call::Start, [number, address, 0]), error);
    }
    let words = [1, PAGES, 0, 0, 0_u64];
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

const MAX_CLIENTS: usize = 4;

pub(crate) fn serve(handle: u64, limit: u64) -> ! {
    let manager = channel(handle);
    let mut clients = [const { None::<Channel> }; MAX_CLIENTS];
    let mut buffer = [0; 1024];
    let mut served = 0;
    loop {
        let mut handles = [&manager.0; 1 + MAX_CLIENTS];
        let mut count = 1;
        for client in clients.iter().flatten() {
            handles[count] = &client.0;
            count += 1;
        }
        ok(wait(&handles[..count], None));

        match manager.receive(&mut buffer, NOW) {
            Ok(received) if received.kind == supervision::CLIENT => {
                let client = Channel(one_handle(received));
                // Senza posto il canale si chiude e il client lo viene a sapere.
                if let Some(slot) = clients.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some(client);
                }
            }
            Ok(_) | Err(CallError::TimedOut) => {}
            Err(CallError::Closed) => nova_rt::exit(0),
            Err(error) => fail(error),
        }
        for slot in &mut clients {
            let Some(client) = slot else {
                continue;
            };
            let result = client.receive(&mut buffer, NOW).and_then(|received| {
                served += 1;
                assert!(served <= limit, "interruzione prevista dalla prova");
                buffer[..received.length].reverse();
                let mut reply = Message {
                    protocol: PROTOCOL,
                    kind: REPLY,
                    data: &buffer[..received.length],
                    ..Message::default()
                };
                client.send(&mut reply, NOW)
            });
            match result {
                Ok(()) | Err(CallError::TimedOut) => {}
                Err(_) => *slot = None,
            }
        }
    }
}

/// Chiede un servizio al gestore finché non è disponibile.
fn connect(manager: &Channel, name: &str) -> Channel {
    for _ in 0..500 {
        let mut request = Message {
            protocol: supervision::PROTOCOL,
            kind: supervision::CONNECT,
            data: name.as_bytes(),
            ..Message::default()
        };
        ok(manager.send(&mut request, None));
        let received = ok(manager.receive(&mut [], None));
        if received.kind == supervision::CONNECTED {
            return Channel(one_handle(received));
        }
        assert!(
            received.kind == supervision::UNAVAILABLE,
            "risposta inattesa"
        );
        ok(nova_rt::sleep(Duration::from_millis(5)));
    }
    panic!("servizio mai disponibile")
}

pub(crate) fn request(handle: u64, count: u64) {
    let manager = channel(handle);
    // Un messaggio che il gestore deve ignorare.
    ok(manager.send(&mut text(b"altro"), None));
    let mut service = connect(&manager, "eco");
    let mut buffer = [0; 8];
    for round in 0..count {
        let data = round.to_le_bytes();
        let ask = |service: &Channel, buffer: &mut [u8]| {
            let mut request = Message {
                protocol: PROTOCOL,
                kind: REQUEST,
                data: &data,
                ..Message::default()
            };
            service.send(&mut request, None)?;
            service.receive(buffer, None)
        };
        // Se il servizio si interrompe la richiesta va ripetuta a quello nuovo.
        while let Err(error) = ask(&service, &mut buffer) {
            if error != CallError::Closed {
                fail(error);
            }
            service = connect(&manager, "eco");
        }
        assert!(buffer == round.to_be_bytes(), "risposta errata");
    }
}
