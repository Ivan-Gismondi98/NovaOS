//! Prove delle code di pacchetti.

use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Handle, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::pipe;
use nova_rt::queue::{
    self, MAX_NOTE, MAX_RECORD, MAX_RECORD_HANDLES, QUEUE_CAPACITY, Reading, Sender, Taken, Taker,
};
use nova_rt::thread::{self, Thread};
use nova_rt::{Call, CallError, Rights};

use crate::PAGE;
use crate::ipc::{NOW, expect, ok, raw};

const LIMIT: Option<Duration> = Some(Duration::from_secs(20));

fn send(sender: &Sender, data: &[u8]) -> Result<(), CallError> {
    sender.try_send(data, &[], &mut [])
}

/// Invia un solo handle.
fn pass(sender: &Sender, handle: Handle) -> Result<(), (CallError, Option<Handle>)> {
    let mut handles = [Some(handle)];
    let result = sender.try_send(b"x", b"nota", &mut handles);
    result.map_err(|error| (error, handles[0].take()))
}

fn take(taker: &Taker, data: &mut [u8], reading: Reading) -> Result<Taken, CallError> {
    taker.try_take(data, &mut [], &mut [], reading)
}

fn take_handle(taker: &Taker) -> Handle {
    let (mut note, mut handles) = ([0; 8], [None, None]);
    let taken = ok(taker.try_take(&mut [0; 8], &mut note, &mut handles, Reading::Whole));
    assert!(taken.note == 4 && note[..4] == *b"nota" && taken.handles == 1);
    let Some(handle) = handles[0].take() else {
        panic!("handle assente");
    };
    handle
}

pub(crate) fn use_queues() {
    let (taker, sender) = ok(queue::create());
    let mut buffer = [0; 16];
    expect(take(&taker, &mut buffer, Reading::Whole), CallError::Busy);
    expect(wait(&[&taker.0], NOW), CallError::TimedOut);
    ok(wait(&[&sender.0], NOW));

    // I confini restano, anche quello di un pacchetto vuoto.
    for data in [b"primo".as_slice(), b"", b"terzo pacchetto", b"quarto"] {
        ok(send(&sender, data));
    }
    ok(wait(&[&taker.0], NOW));
    for reading in [Reading::Peek, Reading::Whole] {
        let taken = ok(take(&taker, &mut buffer, reading));
        assert!(taken.length == 5 && buffer[..5] == *b"primo");
    }
    assert!(ok(take(&taker, &mut buffer, Reading::Whole)) == Taken::default());
    // Un pezzo per volta, oppure perdendo il resto.
    let taken = ok(take(&taker, &mut buffer[..6], Reading::Partial));
    assert!((taken.length, taken.whole) == (6, 15) && buffer[..6] == *b"terzo ");
    let taken = ok(take(&taker, &mut buffer[..3], Reading::Whole));
    assert!((taken.length, taken.whole) == (3, 9) && buffer[..3] == *b"pac");
    let taken = ok(take(&taker, &mut buffer, Reading::Partial));
    assert!(taken.length == 6 && buffer[..6] == *b"quarto");

    fill(&taker, &sender);
    pass_handles(&taker, &sender);
    refuse_bad_requests(&taker, &sender);
    refuse_cycles();
    close();
    transfer();
}

/// Piena: rifiuta finché qualcuno non prende qualcosa.
fn fill(taker: &Taker, sender: &Sender) {
    let block = [7; PAGE];
    for _ in 0..QUEUE_CAPACITY / PAGE {
        ok(send(sender, &block));
    }
    expect(send(sender, b"x"), CallError::Busy);
    expect(wait(&[&sender.0], NOW), CallError::TimedOut);
    let mut buffer = [0; PAGE];
    assert!(ok(take(taker, &mut buffer[..1], Reading::Partial)).length == 1);
    ok(send(sender, b"x"));
    expect(send(sender, b"x"), CallError::Busy);
    let mut left = QUEUE_CAPACITY;
    while left > 0 {
        left -= ok(take(taker, &mut buffer, Reading::Partial)).length;
    }
    // Anche quelli vuoti occupano memoria del kernel.
    let mut count = 0;
    while send(sender, b"").is_ok() {
        count += 1;
    }
    assert!((100..10_000).contains(&count), "pacchetti senza limite");
    for _ in 0..count {
        ok(take(taker, &mut [], Reading::Whole));
    }
    expect(take(taker, &mut [], Reading::Whole), CallError::Busy);
}

fn pass_handles(taker: &Taker, sender: &Sender) {
    let (reader, writer) = ok(pipe::create());
    assert!(pass(sender, writer.0).is_ok());
    // Guardare non basta per riceverlo, e lo spazio deve bastare.
    let taken = ok(taker.try_take(&mut [0; 4], &mut [], &mut [], Reading::Peek));
    assert!((taken.length, taken.note, taken.handles) == (1, 4, 1));
    for (note, count) in [(4, 0), (3, 1)] {
        let mut handles = [None];
        let result = taker.try_take(
            &mut [],
            &mut [0; 4][..note],
            &mut handles[..count],
            Reading::Whole,
        );
        expect(result, CallError::Size);
    }
    let writer = pipe::Writer(take_handle(taker));
    ok(writer.write(b"ciao"));
    drop(writer);
    let mut buffer = [0; 8];
    assert!(ok(reader.read(&mut buffer)) == 4 && ok(reader.read(&mut buffer)) == 0);

    // I primi byte portano con sé la nota e gli handle, gli altri no.
    let event = ok(Event::new());
    let copy = ok(event.0.duplicate(Rights::WAIT | Rights::TRANSFER));
    let memory = ok(SharedMemory::new(PAGE));
    let mut handles = [Some(copy), Some(memory.0)];
    ok(sender.try_send(b"due parti", b"", &mut handles));
    assert!(handles == [None, None], "handle ancora presenti");
    let mut arrived = [const { None }; 4];
    let taken = ok(taker.try_take(&mut buffer[..4], &mut [], &mut arrived, Reading::Partial));
    assert!((taken.length, taken.handles) == (4, 2));
    let [Some(copy), Some(memory), None, None] = arrived else {
        panic!("handle fuori posto");
    };
    ok(SharedMemory(memory).map(true));
    ok(event.signal());
    ok(wait(&[&copy], NOW));
    let taken = ok(take(taker, &mut buffer, Reading::Partial));
    assert!((taken.length, taken.handles) == (5, 0) && buffer[..5] == *b"parti");
}

fn refuse_bad_requests(taker: &Taker, sender: &Sender) {
    let (input, output) = (taker.0.raw(), sender.0.raw());
    let words = |flags: u64, data: u64, length: u64, note: u64, handles: u64, count: u64| {
        [1 | flags << 32, data, length, data, note, handles, count]
    };
    let byte = [0_u64; 2].as_mut_ptr().addr() as u64;
    for address in [0, 1 << 47, u64::MAX - 7] {
        expect(raw(Call::CreateQueue, [address, 0, 0]), CallError::Address);
        expect(
            raw(Call::SendRecord, [output, address, 0]),
            CallError::Address,
        );
        expect(
            raw(Call::TakeRecord, [input, address, 0]),
            CallError::Address,
        );
    }
    let too_long = MAX_RECORD as u64 + 1;
    let too_many = MAX_RECORD_HANDLES as u64 + 1;
    for (mut words, error) in [
        (words(0, 1, 8, 0, 0, 0), CallError::Address),
        (words(0, 1 << 47, 8, 0, 0, 0), CallError::Address),
        (words(0, 1, 0, 8, 0, 0), CallError::Address),
        (words(0, byte, 0, 0, 1, 1), CallError::Address),
        (words(0, byte, too_long, 0, 0, 0), CallError::Size),
        (words(0, byte, u64::MAX, 0, 0, 0), CallError::Size),
        (
            words(0, byte, 0, MAX_NOTE as u64 + 1, 0, 0),
            CallError::Size,
        ),
        (words(0, byte, 0, 0, byte, too_many), CallError::Size),
        (words(0, byte, 0, 0, byte, u64::MAX), CallError::Size),
        (words(1, byte, 0, 0, 0, 0), CallError::Argument),
        // Il numero indicato vale zero.
        (words(0, byte, 0, 0, byte, 1), CallError::Handle),
    ] {
        let address = words.as_mut_ptr().addr() as u64;
        expect(raw(Call::SendRecord, [output, address, 0]), error);
    }
    let mut version = [2, 0, 0, 0, 0, 0, 0_u64];
    let address = version.as_mut_ptr().addr() as u64;
    expect(
        raw(Call::SendRecord, [output, address, 0]),
        CallError::Version,
    );
    let mut flags = words(4, byte, 0, 0, 0, 0);
    let address = flags.as_mut_ptr().addr() as u64;
    expect(
        raw(Call::TakeRecord, [input, address, 0]),
        CallError::Argument,
    );
    let mut valid = words(0, byte, 0, 0, 0, 0);
    let address = valid.as_mut_ptr().addr() as u64;
    expect(raw(Call::TakeRecord, [input, address, 0]), CallError::Busy);
    expect(
        raw(Call::TakeRecord, [output, address, 0]),
        CallError::Rights,
    );
    expect(
        raw(Call::SendRecord, [input, address, 0]),
        CallError::Rights,
    );
    expect(raw(Call::SendRecord, [1, address, 0]), CallError::Handle);

    // Con un errore gli handle restano a chi invia, tutti.
    let events = [ok(Event::new()), ok(Event::new())];
    let fixed = ok(events[0].0.duplicate(Rights::SIGNAL));
    let free = ok(events[1].0.duplicate(Rights::TRANSFER | Rights::SIGNAL));
    let mut handles = [Some(free), Some(fixed)];
    expect(sender.try_send(b"", b"", &mut handles), CallError::Rights);
    ok(handles
        .iter()
        .flatten()
        .try_for_each(|handle| raw(Call::Signal, [handle.raw(), 0, 0]).map(drop)));
    let [near, _far] = ok(Channel::pair());
    let Err((CallError::Argument, Some(near))) = pass(sender, near.0) else {
        panic!("canale accettato");
    };
    expect(Channel(near).receive(&mut [], NOW), CallError::TimedOut);
}

/// Una coda non finisce mai dentro sé stessa, nemmeno attraverso altre.
fn refuse_cycles() {
    let (taker, sender) = ok(queue::create());
    let (other_taker, other_sender) = ok(queue::create());
    let copy = ok(taker.try_clone());
    let Err((CallError::Busy, Some(_))) = pass(&sender, copy.0) else {
        panic!("coda dentro sé stessa");
    };
    // La prima viaggia nella seconda: finché ci resta non può riceverne altre, e la seconda non può viaggiare.
    assert!(pass(&other_sender, ok(taker.try_clone()).0).is_ok());
    let copy = ok(other_taker.try_clone());
    let Err((CallError::Busy, Some(copy))) = pass(&sender, copy.0) else {
        panic!("code una dentro l'altra");
    };
    let (_third_taker, third) = ok(queue::create());
    let Err((CallError::Busy, Some(copy))) = pass(&third, copy) else {
        panic!("catena di code");
    };
    // I byte e i capi per inviare passano comunque.
    ok(send(&sender, b"byte"));
    assert!(pass(&sender, ok(other_sender.try_clone()).0).is_ok());
    let arrived = Taker(take_handle(&other_taker));
    assert!(ok(take(&arrived, &mut [0; 8], Reading::Whole)).length == 4);
    drop(take_handle(&taker));
    // Ora non viaggia più nessuno.
    assert!(pass(&sender, copy).is_ok());
    // Restano in viaggio alla chiusura: nessuna delle due deve sopravvivere.
    assert!(pass(&third, ok(sender.try_clone()).0).is_ok());
}

/// Un capo si chiude quando ne scompaiono tutti gli handle, anche in viaggio.
fn close() {
    let (taker, sender) = ok(queue::create());
    let (other_taker, other_sender) = ok(queue::create());
    assert!(pass(&other_sender, ok(sender.try_clone()).0).is_ok());
    ok(send(&sender, b"fine"));
    drop(sender);
    let mut buffer = [0; 8];
    assert!(ok(take(&taker, &mut buffer, Reading::Whole)).length == 4);
    expect(take(&taker, &mut buffer, Reading::Whole), CallError::Busy);
    // Nessuno la può più ricevere: si chiude anche quella che conteneva.
    drop(other_taker);
    ok(wait(&[&taker.0], NOW));
    expect(take(&taker, &mut buffer, Reading::Whole), CallError::Closed);
    ok(wait(&[&other_sender.0], NOW));
    expect(send(&other_sender, b""), CallError::Closed);
}

const COUNT: usize = 3000;

/// Due thread inviano insieme, altri due ricevono.
fn transfer() {
    extern "C" fn send_all(sender: usize) -> ! {
        let Some(handle) = Handle::from_raw(sender as u64) else {
            panic!("coda assente");
        };
        let sender = Sender(handle);
        for index in 0..COUNT {
            let data = [index as u8; 300];
            while let Err(error) = send(&sender, &data[..index % 300]) {
                assert!(error == CallError::Busy);
                ok(wait(&[&sender.0], LIMIT));
            }
        }
        drop(sender);
        // SAFETY: nulla di questo stack è condiviso.
        unsafe { thread::exit() }
    }
    let (taker, sender) = ok(queue::create());
    let threads = [ok(sender.try_clone()), sender].map(|sender| {
        let number = sender.0.raw() as usize;
        core::mem::forget(sender);
        // SAFETY: l'handle passa al thread.
        ok(unsafe { Thread::start(0, send_all, number) })
    });
    let other = ok(taker.try_clone());
    let (mut count, mut bytes) = (0, 0);
    let mut buffer = [0; 300];
    for taker in [&taker, &other].into_iter().cycle() {
        match take(taker, &mut buffer, Reading::Whole) {
            Ok(taken) => {
                let data = &buffer[..taken.length];
                assert!(data.iter().all(|byte| *byte == data[0]), "pacchetti misti");
                count += 1;
                bytes += taken.length;
            }
            Err(CallError::Busy) => drop(ok(wait(&[&taker.0], LIMIT))),
            Err(CallError::Closed) => break,
            Err(error) => panic!("{error:?}"),
        }
    }
    assert!(count == 2 * COUNT && bytes == 2 * (0..COUNT).map(|index| index % 300).sum::<usize>());
    for thread in &threads {
        ok(wait(&[&thread.0], LIMIT));
    }
}
