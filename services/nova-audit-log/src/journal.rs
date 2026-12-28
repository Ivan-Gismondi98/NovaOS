//! Scrittura del registro in due file di dimensione limitata.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;
use core::time::Duration;

use crate::date::Date;
use crate::{Event, Refusal, Result as Outcome};

/// Byte di ciascun file. Quando quello in uso è pieno sostituisce il precedente.
pub const MAX_FILE: u64 = 256 << 10;
/// Operazioni che un servizio può registrare in un intervallo di [`WINDOW`]: chi ne segnala troppe
/// farebbe scomparire quelle degli altri.
pub const MAX_EVENTS: u32 = 60;
pub const WINDOW: Duration = Duration::from_secs(60);
/// Parte finale di un file letta per riprendere la numerazione. Contiene più righe intere.
const TAIL: usize = 1024;
/// Chi ha avviato il gestore dei servizi. Nessun servizio può chiamarsi così.
pub(crate) const OWNER: &str = "NOVA";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Current,
    Previous,
}

/// File del registro. Ogni modifica è sul disco quando la funzione termina.
pub trait Store {
    type Error;

    /// Lunghezza di un file, zero se non esiste.
    fn length(&mut self, file: File) -> Result<u64, Self::Error>;
    /// Riempie `target` con i byte che iniziano da `position`.
    fn read(&mut self, file: File, position: u64, target: &mut [u8]) -> Result<(), Self::Error>;
    /// Aggiunge una riga in fondo al file in uso, che crea se non esiste.
    fn append(&mut self, line: &[u8]) -> Result<(), Self::Error>;
    /// Accorcia il file in uso.
    fn truncate(&mut self, length: u64) -> Result<(), Self::Error>;
    /// Il file in uso sostituisce il precedente.
    fn rotate(&mut self) -> Result<(), Self::Error>;
}

/// Operazioni recenti di un servizio.
#[derive(Debug)]
struct Origin {
    name: String,
    since: Duration,
    count: u32,
}

/// Fin dove è arrivato chi legge, andando all'indietro.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cursor(Option<Place>);

#[derive(Clone, Copy, Debug)]
struct Place {
    file: File,
    /// Byte che precedono le righe già lette.
    end: u64,
    /// Valore di [`Journal::rotations`] quando la posizione era giusta.
    rotations: u32,
}

#[derive(Debug)]
pub struct Journal<S> {
    store: S,
    /// Volte in cui il file in uso ha sostituito il precedente.
    rotations: u32,
    length: u64,
    next: u64,
    /// Uno per ogni servizio che ha registrato qualcosa: il gestore ne limita il numero.
    origins: Vec<Origin>,
}

impl<S: Store> Journal<S> {
    /// Riprende il registro. Una riga rimasta a metà dopo un'interruzione viene tolta.
    pub fn open(mut store: S) -> Result<Self, S::Error> {
        let mut length = store.length(File::Current)?;
        let mut tail = [0; TAIL];
        let read = read_tail(&mut store, File::Current, length, &mut tail)?;
        let complete = read.iter().rposition(|byte| *byte == b'\n');
        let complete = complete.map_or(0, |end| end + 1);
        let mut last = last_number(&read[..complete]);
        let extra = (read.len() - complete) as u64;
        if complete == 0 && length > extra {
            // Non è un registro: si conserva così com'è e se ne inizia un altro.
            store.rotate()?;
            length = 0;
        } else if extra > 0 {
            length -= extra;
            store.truncate(length)?;
        }
        if last.is_none() {
            let length = store.length(File::Previous)?;
            last = last_number(read_tail(&mut store, File::Previous, length, &mut tail)?);
        }
        Ok(Self {
            store,
            rotations: 0,
            length,
            next: last.unwrap_or(0).saturating_add(1),
            origins: Vec::new(),
        })
    }

    /// Registra un'operazione e ne restituisce il numero. `origin` è il nome garantito dal gestore,
    /// `now` il tempo dall'avvio, `date` quello dal 1970.
    pub fn record(
        &mut self,
        origin: &str,
        event: &Event<'_>,
        now: Duration,
        date: Option<Duration>,
    ) -> Result<Result<u64, Refusal>, S::Error> {
        let origin = if origin.is_empty() { OWNER } else { origin };
        match self.count(origin, now) {
            count if count <= MAX_EVENTS => self.write(origin, event, date).map(Ok),
            count => {
                // Chi legge deve sapere che manca qualcosa, ma una volta sola.
                if count == MAX_EVENTS + 1 {
                    let event = Event {
                        action: "limite-superato",
                        subject: "registro",
                        result: Outcome::Denied,
                    };
                    self.write(origin, &event, date)?;
                }
                Ok(Err(Refusal::TooMany))
            }
        }
    }

    /// Righe intere che precedono `cursor`, all'inizio di `buffer`. Ne restituisce la lunghezza, zero se sono finite.
    pub fn read_back(&mut self, cursor: &mut Cursor, buffer: &mut [u8]) -> Result<usize, S::Error> {
        let mut place = match cursor.0 {
            None => Place {
                file: File::Current,
                end: self.length,
                rotations: self.rotations,
            },
            Some(place) => match (self.rotations.wrapping_sub(place.rotations), place.file) {
                (0, _) => place,
                // Il file che si stava leggendo è diventato quello precedente.
                (1, File::Current) => Place {
                    file: File::Previous,
                    ..place
                },
                // Non esiste più.
                _ => Place {
                    end: 0,
                    file: File::Previous,
                    ..place
                },
            },
        };
        place.rotations = self.rotations;
        let length = loop {
            if place.end == 0 {
                if place.file == File::Previous {
                    break 0;
                }
                place.file = File::Previous;
                place.end = self.store.length(File::Previous)?;
                continue;
            }
            let count = place.end.min(buffer.len() as u64) as usize;
            let start = place.end - count as u64;
            let part = &mut buffer[..count];
            self.store.read(place.file, start, part)?;
            // La prima riga può essere cominciata prima.
            let first = if start == 0 {
                Some(0)
            } else {
                part.iter()
                    .position(|byte| *byte == b'\n')
                    .map(|end| end + 1)
            };
            // Senza una riga intera non è un registro: si va oltre.
            let first = first.filter(|first| *first < count);
            place.end = start + first.unwrap_or(0) as u64;
            if let Some(first) = first {
                part.copy_within(first.., 0);
                break count - first;
            }
        };
        cursor.0 = Some(place);
        Ok(length)
    }

    /// Operazioni di `origin` nell'intervallo attuale, compresa questa.
    fn count(&mut self, origin: &str, now: Duration) -> u32 {
        let index = self.origins.iter().position(|known| known.name == origin);
        let index = index.unwrap_or_else(|| {
            self.origins.push(Origin {
                name: origin.to_string(),
                since: now,
                count: 0,
            });
            self.origins.len() - 1
        });
        let known = &mut self.origins[index];
        if now.saturating_sub(known.since) >= WINDOW {
            known.since = now;
            known.count = 0;
        }
        known.count = known.count.saturating_add(1);
        known.count
    }

    fn write(
        &mut self,
        origin: &str,
        event: &Event<'_>,
        date: Option<Duration>,
    ) -> Result<u64, S::Error> {
        let number = self.next;
        let mut line = String::new();
        // Scrivere in una stringa non può fallire.
        let _ = writeln!(
            line,
            "{number} {} {origin} {} {} {}",
            Date(date),
            event.action,
            event.subject,
            event.result.text()
        );
        let added = line.len() as u64;
        if self.length + added > MAX_FILE {
            self.store.rotate()?;
            self.length = 0;
            self.rotations = self.rotations.wrapping_add(1);
        }
        self.store.append(line.as_bytes())?;
        self.length += added;
        self.next = number.saturating_add(1);
        Ok(number)
    }
}

fn read_tail<'a, S: Store>(
    store: &mut S,
    file: File,
    length: u64,
    tail: &'a mut [u8; TAIL],
) -> Result<&'a [u8], S::Error> {
    let count = length.min(TAIL as u64) as usize;
    let tail = &mut tail[..count];
    if count > 0 {
        store.read(file, length - count as u64, tail)?;
    }
    Ok(tail)
}

/// Numero dell'ultima riga valida.
fn last_number(text: &[u8]) -> Option<u64> {
    let mut lines = text.rsplit(|byte| *byte == b'\n');
    lines.find_map(|line| {
        let number = line.split(|byte| *byte == b' ').next()?;
        str::from_utf8(number).ok()?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use core::convert::Infallible;

    use super::*;

    #[derive(Debug, Default)]
    struct Files {
        current: Vec<u8>,
        previous: Vec<u8>,
    }

    impl Files {
        fn get(&self, file: File) -> &[u8] {
            match file {
                File::Current => &self.current,
                File::Previous => &self.previous,
            }
        }
    }

    impl Store for &mut Files {
        type Error = Infallible;

        fn length(&mut self, file: File) -> Result<u64, Infallible> {
            Ok(self.get(file).len() as u64)
        }

        fn read(&mut self, file: File, position: u64, target: &mut [u8]) -> Result<(), Infallible> {
            let position = position as usize;
            target.copy_from_slice(&self.get(file)[position..position + target.len()]);
            Ok(())
        }

        fn append(&mut self, line: &[u8]) -> Result<(), Infallible> {
            self.current.extend_from_slice(line);
            Ok(())
        }

        fn truncate(&mut self, length: u64) -> Result<(), Infallible> {
            assert!(length < self.current.len() as u64);
            self.current.truncate(length as usize);
            Ok(())
        }

        fn rotate(&mut self) -> Result<(), Infallible> {
            self.previous = core::mem::take(&mut self.current);
            Ok(())
        }
    }

    const EVENT: Event<'_> = Event {
        action: "sessione-avviata",
        subject: "sessione",
        result: Outcome::Success,
    };
    const NOW: Duration = Duration::from_secs(5);

    fn record(files: &mut Files, origin: &str) -> u64 {
        let Ok(mut journal) = Journal::open(files);
        let Ok(number) = journal.record(origin, &EVENT, NOW, None);
        number.unwrap()
    }

    fn text(content: &[u8]) -> &str {
        str::from_utf8(content).unwrap()
    }

    #[test]
    fn numbering_continues_after_a_restart() {
        let mut files = Files::default();
        assert_eq!(record(&mut files, ""), 1);
        assert_eq!(record(&mut files, "utenti"), 2);
        assert_eq!(
            text(&files.current),
            "1 - NOVA sessione-avviata sessione riuscita\n\
             2 - utenti sessione-avviata sessione riuscita\n"
        );
    }

    #[test]
    fn an_interrupted_line_is_removed() {
        let mut files = Files::default();
        record(&mut files, "");
        let complete = files.current.clone();
        record(&mut files, "");
        let both = files.current.clone();
        for length in complete.len()..both.len() {
            files.current = both[..length].to_vec();
            assert_eq!(record(&mut files, ""), 2);
            assert_eq!(files.current, both);
        }
        // Interruzione durante la prima riga.
        files.current = complete[..5].to_vec();
        assert_eq!(record(&mut files, ""), 1);
        assert_eq!(files.current, complete);
    }

    #[test]
    fn unknown_content_is_kept_aside() {
        let mut files = Files {
            current: alloc::vec![0; 5000],
            ..Files::default()
        };
        assert_eq!(record(&mut files, ""), 1);
        assert_eq!(files.previous, [0; 5000]);
        assert!(text(&files.current).starts_with("1 - NOVA "));
        // Una riga illeggibile non azzera la numerazione.
        files.current.extend_from_slice(b"altro\n");
        assert_eq!(record(&mut files, ""), 2);
    }

    #[test]
    fn files_have_a_limit() {
        let mut files = Files::default();
        let Ok(mut journal) = Journal::open(&mut files);
        let mut now = Duration::ZERO;
        let count = 3 * MAX_FILE / 40;
        for number in 1..=count {
            now += WINDOW / MAX_EVENTS;
            assert_eq!(journal.record("", &EVENT, now, None), Ok(Ok(number)));
        }
        let limit = MAX_FILE as usize;
        assert!(files.current.len() <= limit && files.previous.len() <= limit);
        assert!(files.previous.len() > limit - 100);
        // Le righe continuano da un file all'altro.
        let all = [files.previous.as_slice(), &files.current].concat();
        let mut numbers = text(&all)
            .lines()
            .map(|line| last_number(line.as_bytes()).unwrap());
        let first = numbers.next().unwrap();
        assert!(numbers.eq(first + 1..=count));
        // Interruzione appena dopo il cambio di file.
        files.current.clear();
        let last = last_number(&files.previous).unwrap();
        assert_eq!(record(&mut files, ""), last + 1);
    }

    fn numbers(content: &[u8]) -> Vec<u64> {
        let lines = text(content).lines();
        lines
            .map(|line| last_number(line.as_bytes()).unwrap())
            .collect()
    }

    #[test]
    fn lines_are_read_from_the_last_one() {
        let mut files = Files::default();
        let Ok(mut journal) = Journal::open(&mut files);
        let mut buffer = [0; 1000];
        let mut cursor = Cursor::default();
        assert_eq!(journal.read_back(&mut cursor, &mut buffer), Ok(0));
        let mut now = Duration::ZERO;
        let count = 2 * MAX_FILE / 40;
        for _ in 0..count {
            now += WINDOW / MAX_EVENTS;
            assert!(matches!(journal.record("", &EVENT, now, None), Ok(Ok(_))));
        }
        let mut cursor = Cursor::default();
        let mut expected = count;
        loop {
            let Ok(length) = journal.read_back(&mut cursor, &mut buffer);
            if length == 0 {
                break;
            }
            for number in numbers(&buffer[..length]).into_iter().rev() {
                assert_eq!(number, expected);
                expected -= 1;
            }
        }
        // Fino alla prima riga del file precedente.
        assert!(expected < count - MAX_FILE / 60);
        assert_eq!(expected + 1, numbers(&files.previous)[0]);
    }

    #[test]
    fn a_reader_survives_a_change_of_file() {
        let mut files = Files::default();
        let Ok(mut journal) = Journal::open(&mut files);
        let mut now = Duration::ZERO;
        let mut add = |journal: &mut Journal<_>, count| {
            for _ in 0..count {
                now += WINDOW / MAX_EVENTS;
                let Ok(number) = journal.record("", &EVENT, now, None);
                number.unwrap();
            }
        };
        let file = MAX_FILE / 40;
        add(&mut journal, 100);
        let mut buffer = [0; 1000];
        let mut cursor = Cursor::default();
        let Ok(length) = journal.read_back(&mut cursor, &mut buffer);
        let first = numbers(&buffer[..length])[0];
        add(&mut journal, file);
        let Ok(length) = journal.read_back(&mut cursor, &mut buffer);
        assert_eq!(numbers(&buffer[..length]).last(), Some(&(first - 1)));
        // Dopo altri due cambi quelle righe non ci sono più.
        add(&mut journal, 2 * file);
        assert_eq!(journal.read_back(&mut cursor, &mut buffer), Ok(0));
    }

    #[test]
    fn content_without_lines_is_skipped() {
        let mut files = Files {
            previous: alloc::vec![0; 5000],
            ..Files::default()
        };
        record(&mut files, "");
        let Ok(mut journal) = Journal::open(&mut files);
        let mut cursor = Cursor::default();
        let mut buffer = [0; 1000];
        let Ok(length) = journal.read_back(&mut cursor, &mut buffer);
        assert_eq!(numbers(&buffer[..length]), [1]);
        // Solo l'inizio del file potrebbe essere una riga: chi legge la riconosce dal formato.
        let Ok(length) = journal.read_back(&mut cursor, &mut buffer);
        assert!(crate::Record::parse(&buffer[..length]).is_none());
        assert_eq!(journal.read_back(&mut cursor, &mut buffer), Ok(0));
    }

    #[test]
    fn a_noisy_service_is_limited() {
        let mut files = Files::default();
        let Ok(mut journal) = Journal::open(&mut files);
        for _ in 0..MAX_EVENTS {
            assert!(matches!(
                journal.record("rumoroso", &EVENT, NOW, None),
                Ok(Ok(_))
            ));
        }
        for _ in 0..3 {
            let result = journal.record("rumoroso", &EVENT, NOW, None);
            assert_eq!(result, Ok(Err(Refusal::TooMany)));
        }
        // Gli altri continuano, e più tardi anche lui.
        assert_eq!(journal.record("utenti", &EVENT, NOW, None), Ok(Ok(62)));
        let later = journal.record("rumoroso", &EVENT, NOW + WINDOW, None);
        assert_eq!(later, Ok(Ok(63)));
        let notes = text(&files.current).matches("limite-superato").count();
        assert_eq!(notes, 1);
    }
}
