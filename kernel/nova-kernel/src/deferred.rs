//! Lavoro rinviato dagli interrupt.
//!
//! Chi gestisce un interrupt fa il minimo indispensabile e mette qui il resto, che un thread esegue
//! subito dopo. Un lavoro può allocare e attendere, ma ritarda quelli successivi.

use nova_hal::Lock;
use nova_scheduler::{Affinity, Class, ThreadId};

use crate::threads;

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
    worker: Option<ThreadId>,
}

static QUEUE: Lock<Queue> = Lock::new(Queue {
    items: [None; CAPACITY],
    first: 0,
    count: 0,
    worker: None,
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
    let worker = queue.worker;
    drop(queue);
    if let Some(worker) = worker {
        threads::unpark(worker);
    }
    Ok(())
}

pub(crate) fn has_room() -> bool {
    QUEUE.lock().count < CAPACITY
}

/// Avvia il thread che esegue i lavori.
pub(crate) fn init() {
    let worker = threads::spawn(Class::Critical, Affinity::ANY, || {
        loop {
            while let Some(Work { run, argument }) = pop() {
                run(argument);
            }
            threads::park();
        }
    });
    match worker {
        Ok(handle) => QUEUE.lock().worker = Some(handle.id()),
        Err(error) => panic!("thread di servizio non avviato: {error:?}"),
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
