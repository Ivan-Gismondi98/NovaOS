//! Lavoro rinviato dagli interrupt.
//!
//! Chi gestisce un interrupt fa il minimo indispensabile e mette qui il resto, che viene eseguito
//! dopo, con gli interrupt abilitati.

use nova_hal::Lock;

/// Funzione da eseguire con il suo argomento.
#[derive(Clone, Copy)]
pub(crate) struct Work {
    pub(crate) run: fn(usize),
    pub(crate) argument: usize,
}

const CAPACITY: usize = 64;

struct Queue {
    items: [Option<Work>; CAPACITY],
    first: usize,
    count: usize,
}

static QUEUE: Lock<Queue> = Lock::new(Queue {
    items: [None; CAPACITY],
    first: 0,
    count: 0,
});

/// Aggiunge un lavoro. Se la coda è piena lo restituisce, senza eseguirlo.
pub(crate) fn push(work: Work) -> Result<(), Work> {
    let mut queue = QUEUE.lock();
    if queue.count == CAPACITY {
        return Err(work);
    }
    let last = (queue.first + queue.count) % CAPACITY;
    queue.items[last] = Some(work);
    queue.count += 1;
    Ok(())
}

pub(crate) fn has_room() -> bool {
    QUEUE.lock().count < CAPACITY
}

/// Esegue i lavori in attesa, in ordine di arrivo. Se non ce ne sono ferma il processore fino al
/// prossimo interrupt. Al ritorno gli interrupt sono abilitati.
pub(crate) fn run_or_wait() {
    // Con gli interrupt disabilitati nessun lavoro può arrivare tra il controllo e l'attesa.
    let _ = nova_hal::disable_interrupts();
    let mut work = pop();
    if work.is_none() {
        nova_hal::wait_for_interrupt();
        work = pop();
    }
    nova_hal::enable_interrupts();
    while let Some(Work { run, argument }) = work {
        run(argument);
        work = pop();
    }
}

pub(crate) fn run_forever() -> ! {
    loop {
        run_or_wait();
    }
}

fn pop() -> Option<Work> {
    let mut queue = QUEUE.lock();
    let first = queue.first;
    let work = queue.items[first].take()?;
    queue.first = (first + 1) % CAPACITY;
    queue.count -= 1;
    Some(work)
}
