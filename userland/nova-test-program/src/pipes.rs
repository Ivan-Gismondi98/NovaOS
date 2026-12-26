//! Prove dei flussi di byte.

use core::mem::ManuallyDrop;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::pipe::{self, Reader, Writer};
use nova_rt::thread::{self, Thread};
use nova_rt::{Call, CallError, Rights};

use crate::ipc::{NOW, expect, ok, one_handle, raw};

const LIMIT: Option<Duration> = Some(Duration::from_secs(20));
/// Stabilita dal kernel.
const CAPACITY: usize = 16 * 1024;
const TOTAL: usize = 10 * CAPACITY + 123;

fn byte(index: usize) -> u8 {
    (index / 3 % 253) as u8
}

pub(crate) fn use_pipes() {
    let (reader, writer) = ok(pipe::create());
    let mut buffer = [0; 100];
    expect(reader.try_read(&mut buffer), CallError::Busy);
    expect(wait(&[&reader.0], NOW), CallError::TimedOut);
    ok(wait(&[&writer.0], NOW));

    // I byte restano in ordine, senza confini tra una scrittura e l'altra.
    assert!(ok(writer.write(b"uno")) == 3 && ok(writer.write(b"due")) == 3);
    ok(wait(&[&reader.0], NOW));
    assert!(ok(reader.read(&mut buffer[..4])) == 4 && buffer[..4] == *b"unod");
    assert!(ok(reader.read(&mut buffer)) == 2 && buffer[..2] == *b"ue");

    // Pieno: accetta solo ciò che trova posto.
    let block = [7; 5000];
    let accepted: usize = (0..4).map(|_| ok(writer.write(&block))).sum();
    assert!(accepted == CAPACITY, "capienza errata");
    let full = [writer.0.raw(), block.as_ptr().addr() as u64, 1];
    expect(raw(Call::WritePipe, full), CallError::Busy);
    expect(wait(&[&writer.0], NOW), CallError::TimedOut);
    let mut left = CAPACITY;
    while left > 0 {
        left -= ok(reader.read(&mut buffer));
    }

    refuse_bad_requests(&reader, &writer);
    transfer(&reader, writer);
    close();
}

fn refuse_bad_requests(reader: &Reader, writer: &Writer) {
    let (input, output) = (reader.0.raw(), writer.0.raw());
    let valid = [0_u8; 8].as_mut_ptr().addr() as u64;
    for address in [0, 1 << 47, u64::MAX - 7] {
        expect(raw(Call::CreatePipe, [address, 0, 0]), CallError::Address);
        expect(raw(Call::ReadPipe, [input, address, 8]), CallError::Address);
        expect(
            raw(Call::WritePipe, [output, address, 8]),
            CallError::Address,
        );
    }
    // Il codice si può leggere ma non scrivere.
    let code = use_pipes as *const () as u64;
    expect(raw(Call::ReadPipe, [input, code, 8]), CallError::Address);
    expect(raw(Call::ReadPipe, [input, valid, 0]), CallError::Argument);
    // I due capi non si scambiano, e i diritti si possono ridurre.
    expect(raw(Call::ReadPipe, [output, valid, 8]), CallError::Rights);
    expect(raw(Call::WritePipe, [input, valid, 8]), CallError::Rights);
    let idle = ok(writer.0.duplicate(Rights::WAIT));
    expect(
        raw(Call::WritePipe, [idle.raw(), valid, 8]),
        CallError::Rights,
    );
    expect(raw(Call::Send, [output, valid, 0]), CallError::Version);
    expect(raw(Call::WritePipe, [1, valid, 8]), CallError::Handle);
    expect(reader.try_read(&mut [0]), CallError::Busy);
}

/// Un altro thread scrive molto più di quanto il flusso contenga.
fn transfer(reader: &Reader, writer: Writer) {
    static WRITER: AtomicU64 = AtomicU64::new(0);
    extern "C" fn write_all(_: usize) -> ! {
        let Some(handle) = Handle::from_raw(WRITER.load(Ordering::Relaxed)) else {
            panic!("flusso assente");
        };
        // L'altro capo si chiude solo quando anche questo handle scompare.
        let writer = Writer(handle);
        let mut position = 0;
        while position < TOTAL {
            let block: [u8; 777] = core::array::from_fn(|index| byte(position + index));
            let length = block.len().min(TOTAL - position);
            position += ok(writer.write(&block[..length]));
        }
        drop(writer);
        // SAFETY: nulla di questo stack è condiviso.
        unsafe { thread::exit() }
    }
    WRITER.store(writer.0.raw(), Ordering::Relaxed);
    let _moved = ManuallyDrop::new(writer);
    // SAFETY: la funzione non usa l'argomento.
    let thread = ok(unsafe { Thread::start(0, write_all, 0) });
    let mut position = 0;
    let mut buffer = [0; 1500];
    loop {
        let count = ok(reader.read(&mut buffer));
        if count == 0 {
            break;
        }
        for value in &buffer[..count] {
            assert!(*value == byte(position), "contenuto errato");
            position += 1;
        }
    }
    assert!(position == TOTAL, "byte persi");
    ok(wait(&[&thread.0], LIMIT));
}

/// Un capo si chiude quando ne scompaiono tutti gli handle, anche in viaggio in un canale.
fn close() {
    let (reader, writer) = ok(pipe::create());
    let copy = ok(writer.0.duplicate(Rights::SEND | Rights::TRANSFER));
    let [near, far] = ok(Channel::pair());
    let mut message = Message {
        handles: [Some(copy), None, None, None],
        ..Message::default()
    };
    ok(near.send(&mut message, None));
    ok(writer.write(b"fine"));
    drop(writer);
    let mut buffer = [0; 8];
    assert!(ok(reader.read(&mut buffer)) == 4, "byte persi");
    expect(reader.try_read(&mut buffer), CallError::Busy);
    let copy = Writer(one_handle(ok(far.receive(&mut [], None))));
    ok(copy.write(b"!"));
    drop(copy);
    assert!(ok(reader.read(&mut buffer)) == 1 && ok(reader.read(&mut buffer)) == 0);

    let (reader, writer) = ok(pipe::create());
    ok(writer.write(b"perso"));
    drop(reader);
    ok(wait(&[&writer.0], NOW));
    expect(writer.write(b"x"), CallError::Closed);
}
