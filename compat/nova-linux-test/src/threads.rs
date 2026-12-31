//! Thread della libreria standard, che usa blocchi e attese di Linux.

use std::ffi::{c_int, c_long};
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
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
    use_files_together()?;
    use_one_position()?;
    use_one_file_together()?;
    go_on_while_writing()?;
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
                fs::write(&name, &content).unwrap();
                assert!(fs::read(&name).unwrap() == content);
                rounds += 1;
            }
            fs::remove_file(&name).unwrap();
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

/// Più thread usano file propri e uno in comune, con tutte le operazioni che attendono il disco.
fn use_files_together() -> io::Result<()> {
    const ROUNDS: usize = 12;
    const RECORDS: usize = 40;
    let shared = File::create("in-comune")?;
    let mut threads = Vec::new();
    for index in 0..THREADS {
        let mut shared = shared.try_clone()?;
        threads.push(builder().spawn(move || -> io::Result<()> {
            let folder = format!("cartella-{index}");
            fs::create_dir(&folder)?;
            for round in 0..ROUNDS {
                let name = format!("{folder}/file");
                let content: Vec<u8> = (0..150_000 + round * 1000)
                    .map(|position| (position * 7 + index + round) as u8)
                    .collect();
                let mut file = File::options()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(&name)?;
                file.write_all(&content[..100_000])?;
                file.write_all_at(&content[100_000..], 100_000)?;
                assert_eq!(file.stream_position()?, 100_000);
                let mut part = [0; 5000];
                file.read_exact_at(&mut part, 98_000)?;
                assert!(part == content[98_000..103_000]);
                file.rewind()?;
                let mut all = Vec::new();
                file.read_to_end(&mut all)?;
                assert!(all == content);
                file.set_len(1000)?;
                let mut end = File::options().append(true).open(&name)?;
                end.write_all(b"in fondo")?;
                assert_eq!(end.stream_position()?, 1008);
                assert_eq!(file.metadata()?.len(), 1008);
                if round == 0 {
                    file.sync_all()?;
                }
                drop((file, end));
                let other = format!("{folder}/altro");
                fs::rename(&name, &other)?;
                assert!(!fs::exists(&name)?);
                let names: Vec<_> = fs::read_dir(&folder)?.collect::<io::Result<_>>()?;
                assert_eq!(names.len(), 1);
                assert_eq!(names[0].file_name(), "altro");
                fs::remove_file(&other)?;
            }
            fs::remove_dir(&folder)?;
            // Ognuna comincia dove finisce quella precedente, di qualsiasi thread sia.
            for record in 0..RECORDS {
                shared.write_all(format!("{index:03} {record:03}\n").as_bytes())?;
            }
            Ok(())
        })?);
    }
    drop(shared);
    for thread in threads {
        thread.join().unwrap()?;
    }
    let text = fs::read_to_string("in-comune")?;
    let mut lines: Vec<_> = text.lines().collect();
    lines.sort_unstable();
    let expected: Vec<_> = (0..THREADS)
        .flat_map(|index| (0..RECORDS).map(move |record| format!("{index:03} {record:03}")))
        .collect();
    assert_eq!(lines, expected);
    fs::remove_file("in-comune")
}

/// La posizione di un file avanza una volta sola per ogni chiamata, anche quando richiede molte attese del disco.
fn use_one_position() -> io::Result<()> {
    /// Per il servizio dei file sono molte richieste, e non un numero intero.
    const PIECE: usize = 500_000;
    let is_over = Arc::new(AtomicUsize::new(0));
    let other = Arc::clone(&is_over);
    // Con un thread solo le chiamate attendono in un altro modo.
    let other = builder().spawn(move || {
        while other.load(Ordering::Acquire) == 0 {
            thread::sleep(Duration::from_millis(1));
        }
    })?;
    let content: Vec<u8> = (0..4 * PIECE).map(|index| (index / 7) as u8 | 1).collect();
    let mut file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open("a-pezzi")?;
    // La copia ha la stessa posizione.
    let mut copy = file.try_clone()?;
    for (index, piece) in content.chunks(PIECE).enumerate() {
        let file = if index % 2 == 0 { &mut file } else { &mut copy };
        assert_eq!(file.write(piece)?, PIECE);
        assert_eq!(file.stream_position()?, ((index + 1) * PIECE) as u64);
    }
    assert!(fs::read("a-pezzi")? == content);
    // Letture a pezzi, con una che finisce prima.
    file.rewind()?;
    let mut part = vec![0; PIECE + 10_000];
    for index in 0..4 {
        let start = index * part.len();
        let end = content.len().min(start + part.len());
        assert_eq!(copy.read(&mut part)?, end - start);
        assert!(part[..end - start] == content[start..end]);
        assert_eq!(file.stream_position()?, end as u64);
    }
    // In fondo, a pezzi, dopo un'altra scrittura con una posizione propria.
    file.write_all_at(&content[..PIECE], 0)?;
    let mut end = File::options().append(true).open("a-pezzi")?;
    for piece in content.chunks(PIECE) {
        assert_eq!(end.write(piece)?, PIECE);
    }
    assert_eq!(end.stream_position()?, 2 * content.len() as u64);
    assert!(fs::read("a-pezzi")? == [&content[..], &content[..]].concat());
    is_over.store(1, Ordering::Release);
    other.join().unwrap();
    println!("Posizione dei file provata");
    fs::remove_file("a-pezzi")
}

/// Più thread con lo stesso file, ognuno con chiamate che per il servizio dei file sono molte richieste.
fn use_one_file_together() -> io::Result<()> {
    const PIECE: usize = 400_000;
    const ROUNDS: usize = 10;
    unsafe extern "C" {
        fn dup2(old: c_int, new: c_int) -> c_int;
    }

    // Il numero di un file passa a un altro mentre un thread vi scrive: i dati restano nel primo.
    for round in 0..ROUNDS {
        let (first, second) = (File::create("primo")?, File::create("secondo")?);
        let number = first.as_raw_fd();
        let writer = builder().spawn(move || {
            let count = (&first).write(&vec![7; 2 * PIECE]);
            (first, count)
        })?;
        thread::sleep(Duration::from_millis(1 + round as u64));
        // SAFETY: i due numeri sono di file aperti.
        assert_eq!(unsafe { dup2(second.as_raw_fd(), number) }, number);
        let (first, count) = writer.join().unwrap();
        drop((first, second));
        let [first, second] = [fs::read("primo")?, fs::read("secondo")?];
        // Se `dup2` è arrivato prima della scrittura, il file giusto è il secondo.
        let (full, empty) = if first.is_empty() {
            (second, first)
        } else {
            (first, second)
        };
        assert_eq!(count?, full.len());
        assert_eq!((full.len(), empty.len()), (2 * PIECE, 0));
    }

    // Due letture insieme con la stessa posizione: nessun byte perso, e la posizione è alla fine.
    let source = Arc::new(File::options().read(true).write(true).open("primo")?);
    source.set_len(0)?;
    source.write_all_at(&[1; 1000], 0)?;
    for _ in 0..ROUNDS {
        (&*source).rewind()?;
        let mut threads = Vec::new();
        for _ in 0..2 {
            let source = Arc::clone(&source);
            threads.push(builder().spawn(move || (&*source).read(&mut vec![0; PIECE]))?);
        }
        let mut total = 0;
        for thread in threads {
            total += thread.join().unwrap()?;
        }
        assert_eq!((total, (&*source).stream_position()?), (1000, 1000));
    }

    // Due aggiunte insieme, ognuna con il proprio file aperto, non si mescolano.
    for parts in [1, 4] {
        source.set_len(0)?;
        let mut threads = Vec::new();
        for value in 1..=2 {
            threads.push(builder().spawn(move || {
                let part = vec![value; PIECE / parts];
                let parts = vec![io::IoSlice::new(&part); parts];
                let mut file = File::options().append(true).open("primo")?;
                file.write_vectored(&parts)
            })?);
        }
        for thread in threads {
            assert_eq!(thread.join().unwrap()?, PIECE);
        }
        let content = fs::read("primo")?;
        assert_eq!(content.len(), 2 * PIECE);
        let changes = content.windows(2).filter(|pair| pair[0] != pair[1]);
        assert_eq!(changes.count(), 1);
    }
    println!("File usato da più thread provato");
    fs::remove_file("primo")?;
    fs::remove_file("secondo")
}

/// Mentre un thread attende il disco gli altri proseguono.
fn go_on_while_writing() -> io::Result<()> {
    const PARENT: c_long = by_machine(110, 173);
    const STEPS: usize = 40;
    let state = Arc::new([const { AtomicUsize::new(0) }; 2]);
    let shared = Arc::clone(&state);
    let other = builder().spawn(move || {
        let [is_over, count] = &*shared;
        while is_over.load(Ordering::Acquire) == 0 {
            // SAFETY: la chiamata non ha argomenti.
            unsafe { syscall(PARENT) };
            count.fetch_add(1, Ordering::Relaxed);
        }
    })?;
    let content = vec![1; 1 << 20];
    let file = File::create("grande")?;
    let mut steps = Vec::new();
    for _ in 0..4 {
        let before = state[1].load(Ordering::Relaxed);
        // Una chiamata sola, che per il servizio dei file sono molte richieste.
        assert_eq!(file.write_at(&content, 0)?, content.len());
        steps.push(state[1].load(Ordering::Relaxed) - before);
    }
    state[0].store(1, Ordering::Release);
    other.join().unwrap();
    fs::remove_file("grande")?;
    assert!(steps.iter().all(|count| *count > STEPS), "{steps:?}");
    println!("Il disco non ferma gli altri thread: {steps:?}");
    Ok(())
}
