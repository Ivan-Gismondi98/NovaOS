//! Prove della memoria condivisa.

use core::time::Duration;

use nova_rt::ipc::{Event, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{Call, CallError, MAX_SHARED_MEMORY, Rights};

use crate::ipc::{channel, expect, ok, one_handle, raw, text};
use crate::{PAGE, read, write};

const LENGTH: usize = 3 * PAGE;
/// Un'immagine 4K con quattro byte per punto, in pagine intere.
pub(crate) const IMAGE: usize = 3840 * 2160 * 4;
const LIMIT: Option<Duration> = Some(Duration::from_secs(20));

fn pattern(seed: u8) -> [u8; 1000] {
    core::array::from_fn(|index| (index * 13) as u8 ^ seed)
}

fn expect_content(mapping: &Mapping, offset: usize, seed: u8) {
    let mut data = [0; 1000];
    mapping.read(offset, &mut data);
    assert!(data == pattern(seed), "contenuto errato");
}

fn memory(handle: Handle) -> SharedMemory {
    SharedMemory(handle)
}

fn send(handle: u64, memory: &SharedMemory, rights: Rights) {
    let copy = ok(memory.0.duplicate(rights | Rights::TRANSFER));
    let mut message = Message {
        handles: [Some(copy), None, None, None],
        ..text(b"memoria")
    };
    ok(send_channel(handle, &mut message));
}

fn send_channel(handle: u64, message: &mut Message<'_>) -> Result<(), CallError> {
    let channel = channel(handle);
    let result = channel.send(message, LIMIT);
    // L'handle appartiene a chi chiama.
    core::mem::forget(channel);
    result
}

fn receive(handle: u64) -> Handle {
    let channel = channel(handle);
    let received = ok(channel.receive(&mut [0; 16], LIMIT));
    core::mem::forget(channel);
    one_handle(received)
}

/// Crea memoria, la presta e la condivide in scrittura.
pub(crate) fn share(handle: u64) {
    refuse_bad_requests();

    let first = ok(SharedMemory::new(LENGTH));
    let mapping = ok(first.map(true));
    assert!(mapping.length() == LENGTH, "lunghezza errata");
    let mut byte = [0xff; PAGE];
    mapping.read(LENGTH - PAGE, &mut byte);
    assert!(byte == [0; PAGE], "memoria non azzerata");
    // Attraversa il confine tra due pagine, a un indirizzo dispari.
    mapping.write(PAGE - 333, &pattern(1));
    send(handle, &first, Rights::READ);

    let second = ok(SharedMemory::new(PAGE));
    let answer = ok(second.map(false));
    send(handle, &second, Rights::READ | Rights::WRITE);
    // L'altro risponde nella seconda, dopo aver letto la prima.
    let done = Event(receive(handle));
    ok(nova_rt::ipc::wait(&[&done.0], LIMIT));
    expect_content(&answer, 8, 2);
    // La modifica è visibile senza nuovi messaggi, tranne l'avviso.
    mapping.write(PAGE - 333, &pattern(3));
    ok(send_channel(handle, &mut text(b"pronto")));
    // Da qui la memoria resta all'altro, anche dopo la fine di questo programma.
}

/// L'altra parte di [`share`].
pub(crate) fn use_shared(handle: u64) {
    let first = memory(receive(handle));
    let second = memory(receive(handle));
    expect(first.map(true), CallError::Rights);
    let mapping = ok(first.map(false));
    expect_content(&mapping, PAGE - 333, 1);
    ok(second.map(true)).write(8, &pattern(2));

    let done = ok(Event::new());
    let rights = Rights::WAIT | Rights::TRANSFER;
    let mut message = Message {
        handles: [Some(ok(done.0.duplicate(rights))), None, None, None],
        ..text(b"evento")
    };
    ok(send_channel(handle, &mut message));
    ok(done.signal());

    let channel = channel(handle);
    ok(channel.receive(&mut [0; 16], LIMIT));
    expect(channel.receive(&mut [], LIMIT), CallError::Closed);
    // Chi l'ha creata è terminato.
    expect_content(&mapping, PAGE - 333, 3);
    drop(first);
    expect_content(&mapping, PAGE - 333, 3);
}

/// Contenuto diverso per ogni pagina dell'immagine.
fn image_page(page: usize, seed: u64) -> [u64; PAGE / 8] {
    core::array::from_fn(|index| {
        ((page * PAGE / 8 + index) as u64 ^ seed).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    })
}

fn draw(mapping: &Mapping, seed: u64) {
    for page in 0..IMAGE / PAGE {
        let words = image_page(page, seed).map(u64::to_le_bytes);
        mapping.write(page * PAGE, words.as_flattened());
    }
}

fn expect_image(mapping: &Mapping, seed: u64) {
    let mut data = [0; PAGE];
    for page in 0..IMAGE / PAGE {
        mapping.read(page * PAGE, &mut data);
        let expected = image_page(page, seed).map(u64::to_le_bytes);
        assert!(data == expected.as_flattened(), "immagine alterata");
    }
}

/// Disegna due immagini: la seconda prende il posto della prima già ricevuta dall'altro.
pub(crate) fn share_image(handle: u64) {
    // Lascia tabelle di pagine piccole dove andrà l'immagine, che ne usa di grandi.
    let small = ok(SharedMemory::new(256 * PAGE));
    drop([(); 5].map(|()| ok(small.map(true))));
    drop(small);

    let image = ok(SharedMemory::new(IMAGE));
    let mapping = ok(image.map(true));
    let mut page = [0xff; PAGE];
    for start in (0..IMAGE).step_by(PAGE) {
        mapping.read(start, &mut page);
        assert!(page == [0; PAGE], "memoria non azzerata");
    }
    draw(&mapping, 1);
    send(handle, &image, Rights::READ);
    let done = Event(receive(handle));
    ok(nova_rt::ipc::wait(&[&done.0], LIMIT));
    draw(&mapping, 2);
    ok(send_channel(handle, &mut text(b"pronto")));
}

/// L'altra parte di [`share_image`].
pub(crate) fn receive_image(handle: u64) {
    let image = memory(receive(handle));
    let mapping = ok(image.map(false));
    assert!(mapping.length() == IMAGE, "lunghezza errata");
    expect_image(&mapping, 1);
    // Un secondo accesso, tolto subito, non deve danneggiare il primo.
    drop(ok(image.map(false)));

    let done = ok(Event::new());
    let rights = Rights::WAIT | Rights::TRANSFER;
    let mut message = Message {
        handles: [Some(ok(done.0.duplicate(rights))), None, None, None],
        ..text(b"evento")
    };
    ok(send_channel(handle, &mut message));
    ok(done.signal());
    let channel = channel(handle);
    ok(channel.receive(&mut [0; 16], LIMIT));
    expect(channel.receive(&mut [], LIMIT), CallError::Closed);
    // Chi l'ha creata è terminato.
    expect_image(&mapping, 2);
}

fn refuse_bad_requests() {
    let mut value = 0_u64;
    let target = core::ptr::from_mut(&mut value).addr() as u64;
    for length in [0, 1, 4097, MAX_SHARED_MEMORY + 4096, u64::MAX] {
        let result = raw(Call::CreateMemory, [length, 0, 0]);
        expect(result, CallError::Argument);
    }
    // Più di quanto spetti al processo.
    expect(SharedMemory::new(4 << 20), CallError::Memory);

    let shared = ok(SharedMemory::new(2 * PAGE));
    let number = shared.0.raw();
    expect(
        raw(Call::MapMemory, [number, 2, target]),
        CallError::Argument,
    );
    for address in [0, 1 << 47, u64::MAX] {
        let result = raw(Call::MapMemory, [number, 0, address]);
        expect(result, CallError::Address);
    }
    let event = ok(Event::new());
    for (number, error) in [
        (event.0.raw(), CallError::Rights),
        (12345, CallError::Handle),
    ] {
        expect(raw(Call::MapMemory, [number, 0, target]), error);
    }
    // Senza lettura non si ottiene nulla, nemmeno con la scrittura.
    let write_only = memory(ok(shared.0.duplicate(Rights::WRITE)));
    expect(write_only.map(true), CallError::Rights);

    // Il kernel non copia dati che un altro può cambiare nel frattempo.
    let mapping = ok(shared.map(true));
    let start = mapping.start().as_ptr().addr();
    mapping.write(0, b"testo");
    expect(raw(Call::Log, [start as u64, 5, 0]), CallError::Address);
    let result = raw(Call::CreateChannel, [start as u64, 0, 0]);
    expect(result, CallError::Address);
    // Si toglie solo per intero.
    for (address, length) in [(start, PAGE), (start + PAGE, PAGE), (start, 3 * PAGE)] {
        let result = raw(Call::Unmap, [address as u64, length as u64, 0]);
        expect(result, CallError::Address);
    }
    // La stessa memoria a due indirizzi.
    let other = ok(shared.map(false));
    assert!(read(other.start().as_ptr().addr()) == b't', "copia diversa");
    drop(mapping);
    assert!(read(other.start().as_ptr().addr()) == b't', "copia persa");

    // Un limite protegge la memoria del kernel.
    let mut mappings = [const { None }; 256];
    let mut count = 0;
    let error = loop {
        match shared.map(false) {
            Ok(mapping) => mappings[count] = Some(mapping),
            Err(error) => break error,
        }
        count += 1;
    };
    assert!(error == CallError::Memory && count == 255, "nessun limite");
}

/// Accesso vietato, che deve fermare il programma: zero scrive in memoria di sola lettura, uno legge
/// memoria già tolta.
pub(crate) fn misuse(fault: u64) {
    let shared = ok(SharedMemory::new(PAGE));
    let mapping = ok(shared.map(false));
    let address = mapping.start().as_ptr().addr();
    read(address);
    if fault == 0 {
        write(address, 1);
    } else {
        drop(mapping);
        read(address);
    }
}
