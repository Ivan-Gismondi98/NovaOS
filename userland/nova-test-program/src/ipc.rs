//! Prove di handle, eventi e canali.

use core::ptr;
use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Handle, Message, Received, wait};
use nova_rt::{Call, CallError, MAX_WAIT, Rights};

pub(crate) const NOW: Option<Duration> = Some(Duration::ZERO);
pub(crate) const PROTOCOL: u32 = 0x4e4f_0001;
/// Capienza della coda di un canale, stabilita dal kernel.
const QUEUE: usize = 8;

/// Come `Result::unwrap`, ma indica la riga che ha chiamato.
#[track_caller]
pub(crate) fn ok<T>(result: Result<T, CallError>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => fail(error),
    }
}

#[track_caller]
pub(crate) fn fail(error: CallError) -> ! {
    let line = core::panic::Location::caller().line();
    let _ = nova_rt::log("chiamata non riuscita: il codice di uscita indica riga ed errore");
    nova_rt::exit(line * 100 + error as u32)
}

#[track_caller]
pub(crate) fn expect<T>(result: Result<T, CallError>, error: CallError) {
    match result {
        Err(actual) if actual == error => {}
        Err(actual) => fail(actual),
        Ok(_) => {
            let line = core::panic::Location::caller().line();
            nova_rt::exit(line * 100)
        }
    }
}

/// Chiamata con argomenti qualsiasi.
pub(crate) fn raw(call: Call, arguments: [u64; 3]) -> Result<u64, CallError> {
    // SAFETY: le prove passano indirizzi errati oppure memoria propria.
    unsafe { nova_rt::call(call as u64, arguments) }
}

fn all_rights() -> Rights {
    Rights::DUPLICATE | Rights::TRANSFER | Rights::WAIT | Rights::SIGNAL
}

pub(crate) fn channel(handle: u64) -> Channel {
    match Handle::from_raw(handle) {
        Some(handle) => Channel(handle),
        None => panic!("canale iniziale assente"),
    }
}

pub(crate) fn use_handles() {
    let event = ok(Event::new());
    expect(wait(&[&event.0], NOW), CallError::TimedOut);
    ok(event.signal());
    ok(event.signal());
    // Due segnali senza attese nel mezzo valgono come uno.
    assert!(ok(wait(&[&event.0], None)) == 0, "evento sbagliato");
    expect(wait(&[&event.0], NOW), CallError::TimedOut);

    // Il primo oggetto pronto ha la precedenza, l'altro conserva il segnale.
    let other = ok(Event::new());
    ok(other.signal());
    assert!(
        ok(wait(&[&event.0, &other.0], None)) == 1,
        "evento sbagliato"
    );
    ok(event.signal());
    ok(other.signal());
    assert!(
        ok(wait(&[&event.0, &other.0], None)) == 0,
        "evento sbagliato"
    );
    assert!(
        ok(wait(&[&event.0, &other.0], None)) == 1,
        "evento sbagliato"
    );
    let start = nova_rt::now();
    let pause = Duration::from_millis(3);
    expect(wait(&[&event.0], Some(pause)), CallError::TimedOut);
    assert!(nova_rt::now() - start >= pause, "attesa troppo breve");

    // Diritti: si possono solo ridurre.
    let signaler = Event(ok(event.0.duplicate(Rights::SIGNAL)));
    ok(signaler.signal());
    expect(wait(&[&signaler.0], NOW), CallError::Rights);
    expect(signaler.0.duplicate(Rights::SIGNAL), CallError::Rights);
    expect(signaler.0.revoke_derived(), CallError::Rights);
    expect(event.0.duplicate(Rights::SEND), CallError::Rights);
    expect(event.0.duplicate(Rights(u32::MAX)), CallError::Rights);
    expect(
        raw(Call::Duplicate, [event.0.raw(), 1 << 32, 0]),
        CallError::Rights,
    );
    ok(wait(&[&event.0], NOW));

    // Revoca: raggiunge ogni derivato, non l'originale.
    let child = ok(event.0.duplicate(all_rights()));
    let grandchild = Event(ok(child.duplicate(all_rights())));
    ok(grandchild.signal());
    ok(event.0.revoke_derived());
    for result in [signaler.signal(), grandchild.signal()] {
        expect(result, CallError::Revoked);
    }
    expect(wait(&[&event.0, &child], NOW), CallError::Revoked);
    ok(wait(&[&event.0], NOW));
    ok(Event(ok(event.0.duplicate(Rights::SIGNAL))).signal());

    // Handle chiusi, inventati o del tipo sbagliato.
    let closed = child.raw();
    drop(child);
    let replacement = ok(Event::new());
    let [first, _second] = ok(Channel::pair());
    let signal = Call::Signal;
    for number in [0, 1, closed, u64::MAX, replacement.0.raw() + (1 << 16)] {
        expect(raw(signal, [number, 0, 0]), CallError::Handle);
        expect(raw(Call::Close, [number, 0, 0]), CallError::Handle);
        expect(raw(Call::Revoke, [number, 0, 0]), CallError::Handle);
        expect(raw(Call::Duplicate, [number, 0, 0]), CallError::Handle);
        expect(raw(Call::Send, [number, header(&[]), 0]), CallError::Handle);
        let list = [event.0.raw(), number];
        expect(
            raw(Call::Wait, [ptr::from_ref(&list).addr() as u64, 2, 0]),
            CallError::Handle,
        );
    }
    expect(raw(signal, [first.0.raw(), 0, 0]), CallError::Rights);
    // Un canale ha un solo possessore per capo.
    expect(first.0.duplicate(Rights::SEND), CallError::Rights);

    let list = event.0.raw();
    let address = ptr::from_ref(&list).addr() as u64;
    for count in [0, MAX_WAIT as u64 + 1, u64::MAX] {
        expect(raw(Call::Wait, [address, count, 0]), CallError::Argument);
    }
    for address in [0, 1 << 47, u64::MAX - 7] {
        expect(raw(Call::Wait, [address, 1, 0]), CallError::Address);
        expect(
            raw(Call::CreateChannel, [address, 0, 0]),
            CallError::Address,
        );
    }
    // Il codice si può leggere ma non scrivere.
    let code = use_handles as *const () as u64;
    expect(raw(Call::CreateChannel, [code, 0, 0]), CallError::Address);
}

/// Indirizzo dell'intestazione valida di un messaggio vuoto con gli handle indicati.
fn header(handles: &[u64]) -> u64 {
    use core::sync::atomic::{AtomicU64, Ordering};
    static WORDS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
    WORDS[0].store(1 | (handles.len() as u64) << 32, Ordering::Relaxed);
    for (word, handle) in WORDS[3..7].iter().zip(handles) {
        word.store(*handle, Ordering::Relaxed);
    }
    WORDS.as_ptr().addr() as u64
}

pub(crate) fn text(data: &[u8]) -> Message<'_> {
    Message {
        protocol: PROTOCOL,
        kind: data.len() as u32,
        data,
        ..Message::default()
    }
}

pub(crate) fn one_handle(received: Received) -> Handle {
    match received.handles {
        [Some(handle), None, None, None] => handle,
        _ => panic!("un solo handle atteso"),
    }
}

pub(crate) fn use_channels() {
    let mut buffer = [0; 1024];
    let [first, second] = ok(Channel::pair());
    expect(second.receive(&mut buffer, NOW), CallError::TimedOut);
    expect(wait(&[&second.0], NOW), CallError::TimedOut);

    // Ordine, contenuto e coda piena.
    let content: [u8; 1024] = core::array::from_fn(|index| index as u8 ^ 0x5a);
    let length = |index: usize| index * 1024 / (QUEUE - 1);
    for index in 0..QUEUE {
        ok(first.send(&mut text(&content[..length(index)]), NOW));
    }
    expect(
        first.send(&mut text(b"di troppo"), NOW),
        CallError::TimedOut,
    );
    let pause = Some(Duration::from_millis(2));
    expect(
        first.send(&mut text(b"di troppo"), pause),
        CallError::TimedOut,
    );
    for index in 0..QUEUE {
        ok(wait(&[&second.0], NOW));
        let received = ok(second.receive(&mut buffer, NOW));
        assert!(received.protocol == PROTOCOL, "protocollo alterato");
        assert!(received.kind as usize == length(index), "ordine alterato");
        assert!(received.length == length(index), "lunghezza alterata");
        assert!(received.sender != 0, "mittente assente");
        assert!(
            buffer[..received.length] == content[..received.length],
            "dati alterati"
        );
    }

    // Uno spazio troppo piccolo non perde il messaggio e non scrive oltre.
    ok(second.send(&mut text(b"dodici byte!"), NOW));
    let mut small = [7; 8];
    expect(first.receive(&mut small, NOW), CallError::Size);
    assert!(small == [7; 8], "scrittura oltre lo spazio indicato");
    assert!(ok(first.receive(&mut buffer, NOW)).length == 12, "perso");

    pass_handles(&first, &second);
    pass_bad_messages(&first);

    // Alla chiusura arrivano prima i messaggi già inviati.
    ok(first.send(&mut text(b"ultimo"), NOW));
    drop(first);
    assert!(ok(second.receive(&mut buffer, NOW)).length == 6, "perso");
    ok(wait(&[&second.0], NOW));
    expect(second.receive(&mut buffer, None), CallError::Closed);
    let mut message = text(b"nessuno ascolta");
    let event = ok(Event::new());
    message.handles[0] = Some(event.0);
    expect(second.send(&mut message, None), CallError::Closed);
    // L'handle non consegnato resta utilizzabile.
    match message.handles[0].take() {
        Some(handle) => ok(Event(handle).signal()),
        None => panic!("handle perso"),
    }
}

fn pass_handles(first: &Channel, second: &Channel) {
    let mut buffer = [0; 16];
    let event = ok(Event::new());
    let copy = ok(event.0.duplicate(Rights::SIGNAL | Rights::TRANSFER));
    let number = copy.raw();
    let mut message = text(b"evento");
    message.handles[2] = Some(copy);
    ok(first.send(&mut message, NOW));
    expect(raw(Call::Signal, [number, 0, 0]), CallError::Handle);
    let copy = Event(one_handle(ok(second.receive(&mut buffer, NOW))));
    ok(copy.signal());
    ok(wait(&[&event.0], NOW));

    // La revoca raggiunge anche un handle in viaggio.
    let mut message = text(b"");
    message.handles[0] = Some(ok(event.0.duplicate(Rights::SIGNAL | Rights::TRANSFER)));
    ok(first.send(&mut message, NOW));
    ok(event.0.revoke_derived());
    let revoked = Event(one_handle(ok(second.receive(&mut buffer, NOW))));
    expect(revoked.signal(), CallError::Revoked);

    // Senza il diritto di trasferimento l'handle non parte, e nemmeno gli altri.
    let fixed = ok(event.0.duplicate(Rights::SIGNAL));
    let list = [event.0.raw(), fixed.raw()];
    let send = |handles: &[u64]| raw(Call::Send, [first.0.raw(), header(handles), 0]);
    expect(send(&list), CallError::Rights);
    ok(event.signal());
    ok(wait(&[&event.0], NOW));
    expect(send(&[event.0.raw(), event.0.raw()]), CallError::Argument);
    expect(send(&[first.0.raw()]), CallError::Argument);
    expect(send(&[event.0.raw(), 12345]), CallError::Handle);

    // Un canale può viaggiare con i messaggi che contiene.
    let [near, far] = ok(Channel::pair());
    ok(near.send(&mut text(b"in anticipo"), NOW));
    let mut message = text(b"");
    message.handles[0] = Some(far.0);
    ok(first.send(&mut message, NOW));
    let far = Channel(one_handle(ok(second.receive(&mut buffer, NOW))));
    assert!(ok(far.receive(&mut buffer, NOW)).length == 11, "perso");

    // Ma non può finire in una coda che raggiunge lui stesso, direttamente o tramite un altro.
    let mut message = text(b"");
    message.handles[0] = Some(far.0);
    expect(near.send(&mut message, NOW), CallError::Argument);
    let [left, right] = ok(Channel::pair());
    ok(left.send(&mut message, NOW));
    let mut message = text(b"");
    message.handles[0] = Some(right.0);
    expect(near.send(&mut message, NOW), CallError::Argument);
}

fn pass_bad_messages(channel: &Channel) {
    let number = channel.0.raw();
    for call in [Call::Send, Call::Receive] {
        for address in [0, 8, 1 << 47, u64::MAX - 71, u64::MAX] {
            expect(raw(call, [number, address, 0]), CallError::Address);
        }
        // Versione, dati fuori dalla memoria del programma.
        for version in [0, 2, u64::from(u32::MAX)] {
            let words = [version, 0, 0, 0, 0, 0, 0, 0, 0_u64];
            let address = ptr::from_ref(&words).addr() as u64;
            expect(raw(call, [number, address, 0]), CallError::Version);
        }
        for data in [0, 1 << 47, 0xffff_ffff_8000_0000, u64::MAX] {
            let words = [1, data, 16, 0, 0, 0, 0, 0, 0_u64];
            let address = ptr::from_ref(&words).addr() as u64;
            expect(raw(call, [number, address, 0]), CallError::Address);
        }
    }
    // Troppi dati o troppi handle.
    for (count, length) in [(0, 1025), (0, u64::MAX), (5, 0), (u64::from(u32::MAX), 0)] {
        let words = [1 | count << 32, 4096, length, 0, 0, 0, 0, 0, 0_u64];
        let address = ptr::from_ref(&words).addr() as u64;
        expect(raw(Call::Send, [number, address, 0]), CallError::Size);
    }
    // Ricevere in memoria di sola lettura.
    let code = pass_bad_messages as *const () as u64;
    let words = [1, code, 16, 0, 0, 0, 0, 0, 0_u64];
    let address = ptr::from_ref(&words).addr() as u64;
    expect(raw(Call::Receive, [number, address, 0]), CallError::Address);
}

/// Lascia al kernel il compito di eliminare tutto, canali annidati compresi.
pub(crate) fn leave_objects() {
    let mut count = 0;
    while let Ok(event) = Event::new() {
        core::mem::forget(event);
        count += 1;
    }
    assert!(count == 256, "limite diverso da quello previsto");
    expect(Channel::pair(), CallError::Limit);
    // Gli handle vanno da 1 << 16 in su, uno per posto: ne libera la metà per i canali.
    for slot in 0..40 {
        ok(raw(Call::Close, [1 << 16 | slot, 0, 0]));
    }

    // Ogni canale viaggia nel successivo, insieme a un evento. Oltre un certo numero di livelli il
    // kernel rifiuta.
    let [mut near, mut inner] = ok(Channel::pair());
    let mut levels = 0;
    for _ in 0..12 {
        let [next, outer] = ok(Channel::pair());
        let mut message = text(b"dentro");
        message.handles = [Some(inner.0), Some(ok(Event::new()).0), None, None];
        ok(next.send(&mut message, NOW));
        core::mem::forget(near);
        (near, inner) = (next, outer);
        levels += 1;
    }
    assert!(levels == 12, "canali annidati rifiutati");
    core::mem::forget((near, inner));
}

pub(crate) const REQUEST: u32 = 1;
pub(crate) const REPLY: u32 = 2;

pub(crate) fn serve(handle: u64) {
    let channel = channel(handle);
    let mut buffer = [0; 1024];
    loop {
        let received = match channel.receive(&mut buffer, None) {
            Ok(received) => received,
            Err(CallError::Closed) => return,
            Err(error) => fail(error),
        };
        // Un servizio ignora ciò che non conosce.
        if received.protocol != PROTOCOL || received.kind != REQUEST {
            continue;
        }
        let data = &mut buffer[..received.length];
        data.reverse();
        let mut reply = Message {
            protocol: PROTOCOL,
            kind: REPLY,
            data,
            ..Message::default()
        };
        match channel.send(&mut reply, None) {
            Ok(()) => {}
            Err(CallError::Closed) => return,
            Err(error) => fail(error),
        }
        if let [Some(event), ..] = received.handles {
            ok(Event(event).signal());
        }
    }
}

pub(crate) fn request(handle: u64, count: u64) {
    let channel = channel(handle);
    let event = ok(Event::new());
    let mut buffer = [0; 1024];
    let mut service = None;
    for round in 0..count {
        let length = (round * 37 % 1025) as usize;
        let data: [u8; 1024] = core::array::from_fn(|index| (round as usize * 31 + index) as u8);
        let mut unknown = text(b"altro protocollo");
        unknown.protocol += 1;
        ok(channel.send(&mut unknown, None));
        let mut message = Message {
            protocol: PROTOCOL,
            kind: REQUEST,
            data: &data[..length],
            ..Message::default()
        };
        message.handles[0] = Some(ok(event.0.duplicate(Rights::SIGNAL | Rights::TRANSFER)));
        ok(channel.send(&mut message, None));
        let received = ok(channel.receive(&mut buffer, None));
        assert!(received.kind == REPLY, "risposta errata");
        assert!(received.length == length, "lunghezza errata");
        let expected = data[..length].iter().rev();
        assert!(buffer[..length].iter().eq(expected), "dati errati");
        // Il mittente è sempre lo stesso, ed è un processo.
        assert!(
            received.sender != 0 && *service.get_or_insert(received.sender) == received.sender,
            "mittente errato"
        );
        ok(wait(&[&event.0], None));
    }
}

/// Tempo medio di una richiesta breve a [`serve`], con la risposta.
pub(crate) fn measure(handle: u64) {
    const COUNT: u32 = 500;
    let channel = channel(handle);
    let mut buffer = [0; 1024];
    let started = nova_rt::now();
    for _ in 0..COUNT {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: REQUEST,
            data: b"richiesta",
            ..Message::default()
        };
        ok(channel.send(&mut message, None));
        ok(channel.receive(&mut buffer, None));
    }
    crate::report("Richiesta e risposta", nova_rt::now() - started, COUNT);
}

pub(crate) fn request_unanswered(handle: u64) {
    let channel = channel(handle);
    let mut sent = 0;
    let pause = Some(Duration::from_millis(20));
    let result = loop {
        match channel.send(&mut text(b"richiesta"), pause) {
            Ok(()) => sent += 1,
            Err(error) => break error,
        }
        assert!(sent <= QUEUE, "nessun limite ai messaggi in attesa");
    };
    assert!(sent == QUEUE, "coda più corta del previsto");
    assert!(result == CallError::TimedOut, "attesa senza scadenza");
}

pub(crate) fn request_abandoned(handle: u64) {
    let channel = channel(handle);
    // Il servizio può essersi già interrotto.
    match channel.send(&mut text(b"richiesta"), NOW) {
        Ok(()) | Err(CallError::Closed) => {}
        Err(error) => fail(error),
    }
    expect(channel.receive(&mut [0; 16], None), CallError::Closed);
    expect(
        channel.send(&mut text(b"richiesta"), None),
        CallError::Closed,
    );
}
