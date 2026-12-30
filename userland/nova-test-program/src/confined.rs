//! Prove del recinto: un programma ostile, che ha ancora in mente tutti i propri handle, tenta di uscirne.

use core::sync::atomic::{AtomicU32, Ordering};
use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Handle, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::placed::SharedPages;
use nova_rt::process::{confine, own_usage};
use nova_rt::queue::{self, Reading, Sender, Taker};
use nova_rt::thread::{self, Thread};
use nova_rt::{Call, CallError, pipe};

use crate::PAGE;
use crate::ipc::{NOW, expect, ok, raw};

const LIMIT: Option<Duration> = Some(Duration::from_secs(20));

/// Quante chiamate del kernel esistono, almeno.
const CALLS: u64 = 64;

/// Righe con cui l'altro thread racconta che cosa gli succede.
static STEPS: AtomicU32 = AtomicU32::new(0);
const WAITING: u32 = 1;
const REFUSED: u32 = 2;

pub(crate) fn try_to_escape() {
    let [near, far] = ok(Channel::pair());
    let memory = ok(SharedMemory::new(PAGE));
    let pages = ok(SharedPages::new());
    let event = ok(Event::new());
    let (taker, sender) = ok(queue::create());
    let (reader, writer) = ok(pipe::create());
    // Partita prima, arriva dopo: la memoria per i dispositivi non deve entrare.
    send_one(&sender, ok(SharedMemory::new(PAGE)).0);

    let blocked = near.0.raw();
    // SAFETY: il thread usa solo il numero dell'handle, che può perdere valore.
    let thread = ok(unsafe { Thread::start(0, wait_for_message, blocked as usize) });
    while STEPS.load(Ordering::SeqCst) != WAITING {
        nova_rt::yield_now();
    }
    // Il tempo di fermarsi davvero dentro la chiamata.
    ok(nova_rt::sleep(Duration::from_millis(20)));

    ok(confine());
    ok(confine());

    // Chi attendeva un messaggio non attende più nulla.
    ok(wait(&[&thread.0], LIMIT));
    assert!(
        STEPS.load(Ordering::SeqCst) == REFUSED,
        "messaggio ricevuto nel recinto"
    );

    let lost = [&near.0, &far.0, &memory.0].map(Handle::raw);
    refuse_calls(&lost);
    refuse_handles(&lost);
    expect(take_one(&taker), CallError::Rights);

    // Ciò che resta serve a lavorare con chi lo ha avviato.
    ok(event.signal());
    ok(wait(&[&event.0], NOW));
    assert!(ok(writer.write(b"ciao")) == 4);
    assert!(ok(reader.read(&mut [0; 8])) == 4);
    send_one(&sender, ok(pages.try_clone()).0);
    let arrived = ok(take_one(&taker));
    drop(SharedPages(arrived));
    let (_other_taker, other_sender) = ok(queue::create());
    send_one(&sender, other_sender.0);
    send_one(&Sender(ok(take_one(&taker))), ok(Event::new()).0);
    // SAFETY: il thread non usa memoria di questo.
    let thread = ok(unsafe { Thread::start(0, finish, 0) });
    ok(wait(&[&thread.0], LIMIT));
    assert!(ok(own_usage()).pages > 0);
    drop((near, far, memory));
}

/// Ogni chiamata esclusa risponde allo stesso modo, con qualunque argomento: anche il più innocuo.
fn refuse_calls(lost: &[u64]) {
    let mut place = [0_u64; 16];
    let address = place.as_mut_ptr().addr() as u64;
    let mut refused = 0;
    for call in (0..CALLS).filter_map(Call::from_number) {
        if call.is_open_to_confined() {
            continue;
        }
        refused += 1;
        for handle in lost.iter().copied().chain([0, 1, u64::MAX]) {
            for second in [0, 1, address] {
                expect(raw(call, [handle, second, address]), CallError::Rights);
            }
        }
        expect(raw(call, [address, PAGE as u64, 0]), CallError::Rights);
    }
    assert!(refused >= 23, "chiamate escluse: {refused}");
    assert!(place == [0; 16], "una chiamata rifiutata ha scritto");
}

/// I numeri degli handle persi non valgono più nemmeno per le chiamate ammesse.
fn refuse_handles(lost: &[u64]) {
    for handle in lost {
        for call in [
            Call::Close,
            Call::Duplicate,
            Call::Revoke,
            Call::Signal,
            Call::SealPages,
        ] {
            expect(raw(call, [*handle, 0, 0]), CallError::Handle);
        }
        let mut usage = [0_u64; 16];
        let address = usage.as_mut_ptr().addr() as u64;
        expect(
            raw(Call::GetUsage, [*handle, address, 0]),
            CallError::Handle,
        );
        let list = [*handle];
        let address = list.as_ptr().addr() as u64;
        expect(raw(Call::Wait, [address, 1, 0]), CallError::Handle);
    }
}

fn send_one(sender: &Sender, handle: Handle) {
    ok(sender.try_send(b"", b"", &mut [Some(handle)]));
}

fn take_one(taker: &Taker) -> Result<Handle, CallError> {
    let mut handles = [None];
    taker.try_take(&mut [], &mut [], &mut handles, Reading::Whole)?;
    handles[0].take().ok_or(CallError::Closed)
}

extern "C" fn wait_for_message(channel: usize) -> ! {
    let Some(handle) = Handle::from_raw(channel as u64) else {
        panic!("canale assente");
    };
    let channel = Channel(handle);
    STEPS.store(WAITING, Ordering::SeqCst);
    if channel.receive(&mut [0; 8], LIMIT).is_err() {
        STEPS.store(REFUSED, Ordering::SeqCst);
    }
    // Lo possiede chi ha avviato il thread.
    core::mem::forget(channel);
    // SAFETY: nulla di questo stack è condiviso.
    unsafe { thread::exit() }
}

extern "C" fn finish(_: usize) -> ! {
    // SAFETY: nulla di questo stack è condiviso.
    unsafe { thread::exit() }
}
