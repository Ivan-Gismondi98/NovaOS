//! Modifica i dati di partenza e conserva quelli che raggiungono codice nuovo.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::FileExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use crate::coverage::Coverage;
use crate::targets::Target;

/// Dati provati al momento: se il programma termina di colpo dicono con che cosa.
pub(crate) const CURRENT: &str = "in-corso";
/// Una prova dura microsecondi: oltre questo tempo si è bloccata.
const STUCK: Duration = Duration::from_secs(20);
/// Codice di uscita quando una prova si blocca.
pub(crate) const STUCK_CODE: i32 = 3;
const MAX_LENGTH: usize = 128 << 10;

/// Quando fermarsi.
#[derive(Clone, Copy)]
pub(crate) enum Limit {
    Time(Duration),
    #[cfg_attr(not(test), expect(dead_code, reason = "lo usano solo le prove"))]
    Count(u64),
}

/// Numeri pseudocasuali, uguali a ogni esecuzione con lo stesso seme.
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ value >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ value >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ value >> 31
    }

    /// Da zero a `end`, escluso. Zero se `end` è zero.
    fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }
}

/// Errori trovati: punto del codice o descrizione, e dati che lo causano.
pub(crate) type Failures = BTreeMap<String, Vec<u8>>;

pub(crate) struct Outcome {
    pub(crate) runs: u64,
    pub(crate) kept: usize,
    pub(crate) reached: usize,
    pub(crate) failures: Failures,
}

/// Ultimo errore, nella forma `file:riga: messaggio`.
static FAILURE: Mutex<String> = Mutex::new(String::new());

/// Prove iniziate, per accorgersi di quelle che non finiscono.
static STARTED: AtomicU64 = AtomicU64::new(0);

/// Annota gli errori invece di mostrarli.
pub(crate) fn record_panics() {
    panic::set_hook(Box::new(|info| {
        let place = info.location().map_or_else(String::new, |place| {
            format!("{}:{}: ", place.file(), place.line())
        });
        let message = info.payload_as_str().unwrap_or("errore");
        *FAILURE.lock().unwrap_or_else(|error| error.into_inner()) = format!("{place}{message}");
    }));
}

/// Esegue una prova. Restituisce la descrizione dell'errore, se c'è.
pub(crate) fn try_input(target: &Target, input: &[u8]) -> Option<String> {
    let result = panic::catch_unwind(AssertUnwindSafe(|| (target.run)(input)));
    result.is_err().then(|| {
        let failure = FAILURE.lock().unwrap_or_else(|error| error.into_inner());
        failure.clone()
    })
}

/// Prova un bersaglio. In `folder` restano i dati della prova in corso.
pub(crate) fn run(
    target: &Target,
    limit: Limit,
    seed: u64,
    folder: Option<&Path>,
) -> io::Result<Outcome> {
    let current = match folder {
        Some(folder) => {
            watch();
            Some(File::create(folder.join(CURRENT))?)
        }
        None => None,
    };
    let mut random = Random::new(seed);
    let mut coverage = Coverage::default();
    let mut corpus: Vec<Vec<u8>> = Vec::new();
    let mut failures = Failures::new();
    let mut runs = 0;
    let mut attempt = |input: &[u8], coverage: &mut Coverage| -> io::Result<bool> {
        if let Some(current) = &current {
            current.write_all_at(input, 8)?;
            current.write_all_at(&(input.len() as u64).to_le_bytes(), 0)?;
        }
        STARTED.fetch_add(1, Relaxed);
        runs += 1;
        Coverage::start();
        let failure = try_input(target, input);
        let has_news = coverage.has_news();
        if let Some(failure) = failure {
            // Per lo stesso punto basta il dato più breve.
            let place = summary(&failure);
            let known = failures.entry(place).or_insert_with(|| input.to_vec());
            if input.len() < known.len() {
                *known = input.to_vec();
            }
            return Ok(false);
        }
        Ok(has_news)
    };

    let seeds = (target.seeds)();
    // Senza dati validi le modifiche si fermerebbero ai primi controlli.
    assert!(
        !seeds.is_empty(),
        "nessun dato di partenza per {}",
        target.name
    );
    for seed in &seeds {
        if attempt(seed, &mut coverage)? || !Coverage::is_available() {
            corpus.push(seed.clone());
        }
    }
    if corpus.is_empty() {
        corpus.extend(seeds);
    }
    let started = Instant::now();
    let mut count = 0;
    loop {
        let is_over = match limit {
            Limit::Time(time) => count % 64 == 0 && started.elapsed() >= time,
            Limit::Count(limit) => count >= limit,
        };
        if is_over {
            break;
        }
        count += 1;
        // Metà delle volte uno degli ultimi: chi ha appena raggiunto qualcosa promette di più.
        let recent = corpus.len().min(16);
        let index = if random.below(2) == 0 {
            corpus.len() - 1 - random.below(recent)
        } else {
            random.below(corpus.len())
        };
        let other = random.below(corpus.len());
        let mut input = corpus[index].clone();
        change(&mut input, &corpus[other], target.is_fixed, &mut random);
        if attempt(&input, &mut coverage)? {
            corpus.push(input);
        }
    }
    Ok(Outcome {
        runs,
        kept: corpus.len(),
        reached: coverage.count(),
        failures,
    })
}

/// Toglie dal messaggio i valori, che cambiano da una prova all'altra.
fn summary(failure: &str) -> String {
    let first = failure.lines().next().unwrap_or_default();
    let mut words = first.splitn(4, ':');
    let place: Vec<&str> = words.by_ref().take(2).collect();
    let rest: String = words.next().unwrap_or_default().chars().take(100).collect();
    let rest: String = rest
        .chars()
        .map(|letter| if letter.is_ascii_digit() { '#' } else { letter })
        .collect();
    format!("{}:{}", place.join(":"), rest)
}

/// Termina il programma se una prova non finisce.
fn watch() {
    thread::spawn(|| {
        let mut last = u64::MAX;
        loop {
            let started = STARTED.load(Relaxed);
            if started == last && started > 0 {
                process::exit(STUCK_CODE);
            }
            last = started;
            thread::sleep(STUCK);
        }
    });
}

/// Dati della prova interrotta.
pub(crate) fn interrupted(folder: &Path) -> io::Result<Vec<u8>> {
    let mut data = fs::read(folder.join(CURRENT))?;
    let length = data
        .first_chunk()
        .map_or(0, |length| u64::from_le_bytes(*length));
    data.drain(..data.len().min(8));
    data.truncate(usize::try_from(length).unwrap_or(usize::MAX));
    Ok(data)
}

/// Salva i dati di ogni errore e ne restituisce i percorsi.
pub(crate) fn save(folder: &Path, failures: &Failures) -> io::Result<Vec<(String, PathBuf)>> {
    let mut saved = Vec::new();
    for (number, (failure, input)) in (1..).zip(failures) {
        let path = folder.join(format!("errore-{number}"));
        fs::write(&path, input)?;
        saved.push((failure.clone(), path));
    }
    Ok(saved)
}

const INTERESTING: [u64; 14] = [
    0,
    1,
    2,
    0x7f,
    0x80,
    0xff,
    0x100,
    0x7fff,
    0x8000,
    0xffff,
    0x7fff_ffff,
    0xffff_ffff,
    0x7fff_ffff_ffff_ffff,
    0xffff_ffff_ffff_ffff,
];

/// Applica da una a otto modifiche. Con `is_fixed` lunghezza e posizioni restano uguali.
fn change(input: &mut Vec<u8>, other: &[u8], is_fixed: bool, random: &mut Random) {
    for _ in 0..1 << random.below(4) {
        let length = input.len();
        let at = random.below(length);
        let kinds = if is_fixed { 6 } else { 10 };
        match random.below(kinds) {
            0 if length > 0 => input[at] ^= 1 << random.below(8),
            1 if length > 0 => input[at] = random.next() as u8,
            // Un numero piccolo in più o in meno, o un valore al limite, in entrambi gli ordini dei byte.
            kind @ (2 | 3) if length > 0 => {
                let size = 1 << random.below(4);
                let Some(target) = input.get_mut(at..at + size) else {
                    continue;
                };
                let is_big = random.below(4) == 0;
                let mut bytes = [0; 8];
                bytes[..size].copy_from_slice(target);
                if is_big {
                    bytes[..size].reverse();
                }
                let old = u64::from_le_bytes(bytes);
                let new = if kind == 2 {
                    old.wrapping_add(random.below(33) as u64).wrapping_sub(16)
                } else {
                    INTERESTING[random.below(INTERESTING.len())]
                };
                bytes = new.to_le_bytes();
                if is_big {
                    bytes[..size].reverse();
                }
                target.copy_from_slice(&bytes[..size]);
            }
            // Una parte dello stesso dato, o di un altro, al posto di questa.
            4 if length > 0 => {
                let size = random.below(32.min(length - at)) + 1;
                let from = random.below(length - size + 1);
                input.copy_within(from..from + size, at);
            }
            5 if length > 0 && !other.is_empty() => {
                let from = if is_fixed {
                    at.min(other.len() - 1)
                } else {
                    random.below(other.len())
                };
                let size = (random.below(64) + 1)
                    .min(length - at)
                    .min(other.len() - from);
                input[at..at + size].copy_from_slice(&other[from..from + size]);
            }
            6 if length > 0 => {
                let end = at + random.below((length - at).min(64)) + 1;
                input.drain(at..end);
            }
            7 => {
                let size = random.below(16) + 1;
                let byte = random.next() as u8;
                input.splice(at..at, std::iter::repeat_n(byte, size));
            }
            8 if length > 0 => {
                let end = at + random.below((length - at).min(128)) + 1;
                let copy = input[at..end].to_vec();
                let to = random.below(length + 1);
                input.splice(to..to, copy);
            }
            9 if !other.is_empty() => {
                let from = random.below(other.len());
                let end = from + random.below((other.len() - from).min(256)) + 1;
                input.splice(at..at, other[from..end].iter().copied());
            }
            _ => {}
        }
    }
    if !is_fixed {
        input.truncate(MAX_LENGTH);
    }
}
