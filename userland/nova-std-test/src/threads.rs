use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Barrier, Condvar, LazyLock, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use crate::Result;

static DROPPED: AtomicUsize = AtomicUsize::new(0);
static TABLE: LazyLock<HashMap<usize, String>> =
    LazyLock::new(|| (0..100).map(|index| (index, index.to_string())).collect());

struct Counted;

impl Drop for Counted {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

thread_local! {
    static NUMBER: Cell<usize> = const { Cell::new(7) };
    static OWNED: RefCell<Vec<Counted>> = const { RefCell::new(Vec::new()) };
}

/// Somma di molti termini, che il compilatore calcola con i registri vettoriali. L'ordine non cambia mai,
/// quindi neanche l'ultima cifra.
fn series(seed: u32) -> f64 {
    (1..200_000)
        .map(|index| f64::from(std::hint::black_box(index ^ seed)).sqrt().recip())
        .sum()
}

pub(crate) fn check() -> Result {
    let calculations = (0..8).map(|seed| thread::spawn(move || series(seed)));
    for (seed, one) in (0..).zip(calculations.collect::<Vec<_>>()) {
        let result = one.join().map_err(|_| "calcolo interrotto")?;
        assert_eq!(result.to_bits(), series(seed).to_bits(), "calcolo alterato");
    }

    let total = Arc::new(Mutex::new(0));
    let barrier = Arc::new(Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|index| {
            let (total, barrier) = (Arc::clone(&total), Arc::clone(&barrier));
            let builder = thread::Builder::new().name(format!("lavoro {index}"));
            builder.spawn(move || {
                let expected = format!("lavoro {index}");
                assert_eq!(thread::current().name(), Some(expected.as_str()));
                barrier.wait();
                for _ in 0..500 {
                    if let Ok(mut total) = total.lock() {
                        *total += 1;
                    }
                }
                // Dati propri di ogni thread, eliminati alla sua fine.
                assert_eq!(NUMBER.replace(index), 7);
                OWNED.with_borrow_mut(|owned| owned.push(Counted));
                assert_eq!(TABLE[&index], index.to_string());
                NUMBER.get()
            })
        })
        .collect::<std::io::Result<_>>()?;
    for (index, handle) in handles.into_iter().enumerate() {
        assert_eq!(handle.join().ok(), Some(index));
    }
    assert_eq!(total.lock().map(|total| *total).ok(), Some(2000));
    assert_eq!(DROPPED.load(Ordering::Relaxed), 4);
    assert_eq!(NUMBER.get(), 7);

    let (sender, receiver) = mpsc::sync_channel(2);
    thread::scope(|scope| {
        for start in 0..3 {
            let sender = sender.clone();
            scope.spawn(move || (0..50).try_for_each(|index| sender.send(start * 50 + index)));
        }
        drop(sender);
        let mut received: Vec<_> = receiver.iter().collect();
        received.sort_unstable();
        assert!(received.into_iter().eq(0..150));
    });
    let (sender, receiver) = mpsc::channel::<()>();
    let result = receiver.recv_timeout(Duration::from_millis(20));
    assert_eq!(result, Err(RecvTimeoutError::Timeout));
    drop(sender);

    let shared = RwLock::new(vec![0; 8]);
    let (ready, changed) = (Mutex::new(false), Condvar::new());
    thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let guard = ready.lock().map_err(drop)?;
            drop(changed.wait_while(guard, |ready| !*ready).map_err(drop)?);
            let shared = shared.read().map_err(drop)?;
            Ok::<_, ()>(shared.iter().sum::<i32>())
        });
        if let Ok(mut shared) = shared.write() {
            shared.fill(3);
        }
        if let Ok(mut ready) = ready.lock() {
            *ready = true;
        }
        changed.notify_all();
        assert_eq!(waiting.join().ok(), Some(Ok(24)));
    });
    Ok(())
}
