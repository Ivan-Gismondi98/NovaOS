//! Rapporto con la voce naturale, un programma a parte: vedere `voice/nova-natural-voice`.
//!
//! Lo avvia e ne legge le risposte un thread, così chi parla non attende mai. Se il programma manca, è troppo lento o si
//! interrompe, le frasi si dicono con eSpeak NG.

use std::io::{self, BufReader, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use nova_voice_protocol::{Phrase, Reply};

/// Quando la voce naturale è abbastanza veloce. Si può cambiare con un file: vedere [`Self::parse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Centesimi di secondo di voce da preparare in un secondo.
    pub speed: u32,
    /// Quanto si attende l'inizio di una frase, prima di dirla con eSpeak NG.
    pub patience: Duration,
    /// Quanta voce deve essere pronta prima di cominciare.
    pub lead: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            speed: 150,
            patience: Duration::from_millis(700),
            lead: Duration::from_millis(160),
        }
    }
}

impl Limits {
    /// Righe `chiave = valore`, tutte facoltative: `velocita`, `attesa` e `anticipo`, questi due in millisecondi. Ciò che non
    /// si capisce si ignora.
    pub fn parse(text: &str) -> Self {
        let mut limits = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let Ok(value) = value.trim().parse() else {
                continue;
            };
            let time = Duration::from_millis(u64::from(value));
            match key.trim() {
                "velocita" => limits.speed = value,
                "attesa" => limits.patience = time,
                "anticipo" => limits.lead = time,
                _ => {}
            }
        }
        limits
    }
}

/// A che punto è una frase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Speaking,
    Finished,
    /// Il programma non risponde più.
    Lost,
}

/// Programma della voce naturale.
pub struct Natural<W>(Arc<Mutex<State<W>>>);

struct State<W> {
    /// Assente prima dell'avvio e dopo la fine.
    input: Option<W>,
    /// Misurata dal programma quando è pronto.
    speed: Option<u32>,
    /// Frase in corso: le risposte per quelle precedenti si scartano.
    number: u32,
    samples: Vec<i16>,
    is_finished: bool,
}

impl<W: Write + Send + 'static> Natural<W> {
    /// `open` avvia il programma e ne restituisce ingresso e uscita. `wake` viene chiamata a ogni novità.
    pub fn start<R: Read>(
        open: impl FnOnce() -> io::Result<(W, R)> + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let state = Arc::new(Mutex::new(State {
            input: None,
            speed: None,
            number: 0,
            samples: Vec::new(),
            is_finished: true,
        }));
        let shared = Arc::clone(&state);
        thread::Builder::new().spawn(move || {
            if let Ok((input, output)) = open() {
                lock(&shared).input = Some(input);
                let mut output = BufReader::new(output);
                while let Ok(Some(reply)) = Reply::read(&mut output) {
                    lock(&shared).accept(reply);
                    wake();
                }
            }
            // Con l'ingresso chiuso il programma termina, se non l'ha già fatto.
            lock(&shared).input = None;
            wake();
        })?;
        Ok(Self(state))
    }

    /// Velocità misurata. `None` se non può parlare.
    pub fn speed(&self) -> Option<u32> {
        let state = lock(&self.0);
        state.speed.filter(|_| state.input.is_some())
    }

    /// Comincia a preparare una frase e abbandona quella in corso. Falso se il programma non c'è.
    pub fn say(&self, text: &str) -> bool {
        let mut state = lock(&self.0);
        state.number = state.number.wrapping_add(1);
        state.samples.clear();
        state.is_finished = false;
        let phrase = Phrase {
            number: state.number,
            text: text.to_owned(),
        };
        let input = state.input.as_mut();
        let is_sent = input.is_some_and(|input| phrase.write(input).is_ok());
        if !is_sent {
            state.input = None;
        }
        is_sent
    }

    /// Smette di preparare la frase in corso, se non è già finita.
    pub fn stop(&self) {
        if !lock(&self.0).is_finished {
            self.say("");
        }
    }

    /// Aggiunge a `target` i campioni arrivati dall'ultima volta.
    pub fn take(&self, target: &mut Vec<i16>) -> Progress {
        let mut state = lock(&self.0);
        target.append(&mut state.samples);
        match (state.is_finished, &state.input) {
            (true, _) => Progress::Finished,
            (false, Some(_)) => Progress::Speaking,
            (false, None) => Progress::Lost,
        }
    }
}

impl<W> State<W> {
    fn accept(&mut self, reply: Reply) {
        match reply {
            Reply::Ready(speed) => self.speed = Some(speed),
            Reply::Samples(number, samples) if number == self.number => {
                self.samples.extend(samples);
            }
            Reply::End(number) if number == self.number => self.is_finished = true,
            Reply::Samples(..) | Reply::End(_) => {}
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::io::PipeWriter;
    use std::sync::mpsc::{self, Receiver};

    use super::*;

    struct Program {
        natural: Natural<PipeWriter>,
        news: Receiver<()>,
        input: Option<io::PipeReader>,
        output: Option<PipeWriter>,
    }

    impl Program {
        fn start() -> Self {
            let (input, near) = io::pipe().unwrap();
            let (far, output) = io::pipe().unwrap();
            let (sender, news) = mpsc::channel();
            let wake = move || {
                let _ = sender.send(());
            };
            Self {
                natural: Natural::start(move || Ok((near, far)), wake).unwrap(),
                news,
                input: Some(input),
                output: Some(output),
            }
        }

        fn reply(&mut self, reply: Reply) {
            reply.write(self.output.as_mut().unwrap()).unwrap();
            self.news.recv().unwrap();
        }

        fn next(&mut self) -> Phrase {
            Phrase::read(self.input.as_mut().unwrap()).unwrap().unwrap()
        }
    }

    #[test]
    fn only_the_last_phrase_is_heard() {
        let mut program = Program::start();
        assert_eq!(program.natural.speed(), None);
        program.reply(Reply::Ready(300));
        assert_eq!(program.natural.speed(), Some(300));

        assert!(program.natural.say("prima"));
        let first = program.next();
        assert_eq!(first.text, "prima");
        program.reply(Reply::Samples(first.number, vec![1, 2]));
        assert!(program.natural.say("seconda"));
        let second = program.next();
        // Partito prima che il programma sapesse della seconda.
        program.reply(Reply::Samples(first.number, vec![3]));
        program.reply(Reply::Samples(second.number, vec![4]));
        let mut samples = Vec::new();
        assert_eq!(program.natural.take(&mut samples), Progress::Speaking);
        program.reply(Reply::Samples(second.number, vec![5]));
        program.reply(Reply::End(second.number));
        assert_eq!(program.natural.take(&mut samples), Progress::Finished);
        assert_eq!(samples, [4, 5]);

        // Non c'è più nulla da fermare.
        program.natural.stop();
        assert!(program.natural.say("terza"));
        assert_eq!(program.next().text, "terza");
        program.natural.stop();
        assert_eq!(program.next().text, "");
    }

    #[test]
    fn a_closed_program_is_noticed() {
        let mut program = Program::start();
        program.reply(Reply::Ready(300));
        assert!(program.natural.say("prima"));
        program.output = None;
        program.news.recv().unwrap();
        let mut samples = Vec::new();
        assert_eq!(program.natural.take(&mut samples), Progress::Lost);
        assert_eq!(program.natural.speed(), None);
        assert!(!program.natural.say("seconda"));

        let failed = || Err::<(PipeWriter, io::PipeReader), _>(io::ErrorKind::NotFound.into());
        let (sender, news) = mpsc::channel();
        let natural = Natural::start(failed, move || {
            let _ = sender.send(());
        })
        .unwrap();
        news.recv().unwrap();
        assert!(!natural.say("prima"));
    }

    #[test]
    fn limits_can_be_changed() {
        assert_eq!(
            Limits::parse("altro = 3\nvelocita = molta"),
            Limits::default()
        );
        let limits = Limits::parse("velocita = 0\nattesa=60000\n anticipo = 5\n");
        assert_eq!(limits.speed, 0);
        assert_eq!(limits.patience, Duration::from_secs(60));
        assert_eq!(limits.lead, Duration::from_millis(5));
    }
}
