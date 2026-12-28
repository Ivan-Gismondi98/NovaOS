//! Stato della ricerca delle nuove versioni, chiesto da un thread a parte: chi risponde può essere fermo.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_update_search_control::{Activity, Request, Search, State};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Ogni quanto si chiede lo stato, e quando sta per cambiare.
const PERIOD: Duration = Duration::from_secs(60);
const BUSY_PERIOD: Duration = Duration::from_secs(1);
/// Dopo una scelta la ricerca comincia da sé.
const ATTENTION: Duration = Duration::from_secs(30);

pub(crate) enum News {
    State(State),
    /// La scelta non si è potuta conservare.
    Refused,
}

pub(crate) struct UpdatesLink {
    choices: Sender<bool>,
    news: Receiver<News>,
    /// Si legge quando c'è una novità.
    wake: Channel,
}

/// Finisce con la scrivania, se il programma che cerca non risponde e se questo computer non può cercare nulla.
fn follow(search: &Search, choices: &Receiver<bool>, tell: impl Fn(News) -> bool) {
    let mut last = None;
    let mut chosen: Option<Instant> = None;
    while let Ok(state) = search.state() {
        if last != Some(state) && !tell(News::State(state)) {
            return;
        }
        last = Some(state);
        if !state.is_configured {
            return;
        }
        let is_near = chosen.is_some_and(|chosen| chosen.elapsed() < ATTENTION);
        let period = if is_near || state.activity != Activity::Idle {
            BUSY_PERIOD
        } else {
            PERIOD
        };
        match choices.recv_timeout(period) {
            Ok(is_daily) => {
                chosen = Some(Instant::now());
                let result = search.perform(&Request::SetDaily(is_daily));
                if result.is_err() && !tell(News::Refused) {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl UpdatesLink {
    pub(crate) fn start(search: Search) -> Result<Self, CallError> {
        let [wake, far] = Channel::pair()?;
        let (choices, received) = channel();
        let (sender, news) = channel();
        thread::spawn(move || {
            follow(&search, &received, |new| {
                let is_open = sender.send(new).is_ok();
                // Se non entra, la scrivania ha già un avviso da leggere.
                let _ = far.send(&mut Message::default(), NOW);
                is_open
            });
        });
        Ok(Self {
            choices,
            news,
            wake,
        })
    }

    /// Falso se il programma che cerca non risponde più.
    pub(crate) fn choose(&self, is_daily: bool) -> bool {
        self.choices.send(is_daily).is_ok()
    }

    pub(crate) fn handle(&self) -> &Handle {
        &self.wake.0
    }

    /// Le novità, e vero se non ne arriveranno altre.
    pub(crate) fn news(&self) -> (Vec<News>, bool) {
        let end = loop {
            if let Err(error) = self.wake.receive(&mut [], NOW) {
                break error;
            }
        };
        (self.news.try_iter().collect(), end != CallError::TimedOut)
    }
}
