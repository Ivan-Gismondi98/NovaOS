//! Thread della libreria standard, che usa blocchi e attese di Linux.

use std::ffi::{c_int, c_long};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};
use std::{cell, env, io, process, ptr, thread};

use crate::{by_machine, syscall};

const THREADS: usize = 6;

thread_local! {
    static OWN: cell::Cell<usize> = const { cell::Cell::new(0) };
}

/// Meno del predefinito di Rust, 2 MiB: NOVA OS li occupa subito.
fn builder() -> thread::Builder {
    thread::Builder::new().stack_size(64 * 1024)
}

pub(crate) fn check() -> io::Result<()> {
    share_a_lock()?;
    exchange()?;
    use_calls_together()?;
    wake_and_change()?;

    // Un errore di un thread non coinvolge gli altri.
    let failed = builder().spawn(|| {
        std::panic::resume_unwind(Box::new(5));
    })?;
    assert!(failed.join().is_err());

    // Molti più thread di quanti ne esistano insieme: ognuno restituisce le proprie risorse.
    let ended = Arc::new(AtomicUsize::new(0));
    for _ in 0..100 {
        let ended = Arc::clone(&ended);
        let thread = builder().spawn(move || ended.fetch_add(1, Ordering::Relaxed))?;
        thread.join().unwrap();
    }
    assert_eq!(ended.load(Ordering::Relaxed), 100);
    println!("Thread provati");
    Ok(())
}

/// Una sola chiamata modifica un numero e sveglia chi lo attende, come fanno le librerie Qt.
fn wake_and_change() -> io::Result<()> {
    const FUTEX: c_long = by_machine(202, 98);
    const WAIT: c_int = 128;
    const WAKE_AND_CHANGE: c_int = 128 | 5;
    /// Scrive 7, e sveglia se prima c'era 1.
    const RULE: u32 = 7 << 12 | 1;
    let numbers = Arc::new([const { AtomicU32::new(1) }; 2]);
    let shared = Arc::clone(&numbers);
    let waiter = builder().spawn(move || {
        while shared[1].load(Ordering::Acquire) == 1 {
            // SAFETY: il numero esiste per tutta l'attesa.
            unsafe { syscall(FUTEX, shared[1].as_ptr(), WAIT, 1, ptr::null::<()>()) };
        }
    })?;
    thread::sleep(Duration::from_millis(20));
    let [first, second] = &*numbers;
    let change = || {
        // SAFETY: i due numeri esistono per tutta la chiamata.
        unsafe {
            syscall(
                FUTEX,
                first.as_ptr(),
                WAKE_AND_CHANGE,
                1,
                1_usize,
                second.as_ptr(),
                RULE,
            )
        }
    };
    let woken = change();
    assert!((0..=1).contains(&woken), "{woken}");
    assert_eq!(second.load(Ordering::Relaxed), 7);
    waiter.join().unwrap();
    assert_eq!(change(), 0);
    Ok(())
}

fn share_a_lock() -> io::Result<()> {
    const ROUNDS: usize = 2000;
    let total = Arc::new(Mutex::new(0));
    let start = Arc::new(Barrier::new(THREADS));
    let threads: Vec<_> = (0..THREADS)
        .map(|index| {
            let (total, start) = (Arc::clone(&total), Arc::clone(&start));
            builder().spawn(move || {
                OWN.set(index);
                start.wait();
                for _ in 0..ROUNDS {
                    *total.lock().unwrap() += 1;
                }
                assert_eq!(OWN.get(), index);
            })
        })
        .collect::<io::Result<_>>()?;
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(*total.lock().unwrap(), THREADS * ROUNDS);
    assert_eq!(OWN.get(), 0);

    // Attesa che nessuno interrompe.
    let pair = (Mutex::new(()), Condvar::new());
    let begin = Instant::now();
    let limit = Duration::from_millis(50);
    let (_guard, result) = pair.1.wait_timeout(pair.0.lock().unwrap(), limit).unwrap();
    assert!(result.timed_out() && begin.elapsed() >= limit);
    Ok(())
}

/// Un thread fermo in lettura non deve bloccare quello che scrive.
fn exchange() -> io::Result<()> {
    let (mut reader, mut writer) = io::pipe()?;
    let (sender, receiver) = mpsc::channel();
    let read = builder().spawn(move || {
        sender.send(()).unwrap();
        let mut total = 0;
        let mut buffer = [0; 1000];
        loop {
            match reader.read(&mut buffer).unwrap() {
                0 => return total,
                count => total += count,
            }
        }
    })?;
    receiver.recv().unwrap();
    thread::sleep(Duration::from_millis(20));
    // Più di quanto un flusso contenga: anche chi scrive deve attendere.
    writer.write_all(&vec![1; 300_000])?;
    drop(writer);
    assert_eq!(read.join().unwrap(), 300_000);
    Ok(())
}

/// Memoria, file e altri programmi, mentre gli altri thread proseguono.
fn use_calls_together() -> io::Result<()> {
    let running = Arc::new(AtomicU32::new(1));
    let mut threads = Vec::new();
    for index in 0..3 {
        let running = Arc::clone(&running);
        threads.push(builder().spawn(move || {
            let name = format!("thread-{index}");
            let mut rounds = 0;
            while rounds == 0 || running.load(Ordering::Relaxed) != 0 {
                let content = vec![index as u8; 200_000 + rounds];
                std::fs::write(&name, &content).unwrap();
                assert!(std::fs::read(&name).unwrap() == content);
                rounds += 1;
            }
            std::fs::remove_file(&name).unwrap();
        })?);
    }
    for _ in 0..3 {
        let output = process::Command::new(env::current_exe()?)
            .args(["figlio", "scrivi"])
            .output()?;
        assert_eq!(output.stdout, b"riga di un altro programma\n");
    }
    running.store(0, Ordering::Relaxed);
    for thread in threads {
        thread.join().unwrap();
    }
    Ok(())
}
