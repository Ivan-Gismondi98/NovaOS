//! Schede audio in uso. Quando una si ferma si passa a un'altra, e intanto se ne chiedono di nuove.

use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_service::Resources;
use nova_sound::{Broken, Description, Direction};
use nova_sound_port::{Card, CardError, Receiver, Sender};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Attesa prima di chiedere di nuovo le schede. Raddoppia ogni volta, fino al massimo.
const FIRST_RETRY: Duration = Duration::from_millis(200);
const LAST_RETRY: Duration = Duration::from_secs(20);

/// La scheda non funziona più.
pub(crate) struct Lost;

impl From<Broken> for Lost {
    fn from(_: Broken) -> Self {
        Self
    }
}

impl From<CardError> for Lost {
    fn from(_: CardError) -> Self {
        Self
    }
}

impl From<CallError> for Lost {
    fn from(_: CallError) -> Self {
        Self
    }
}

struct Known {
    /// Mai riutilizzato.
    number: u32,
    card: Card,
    offers: Description,
}

/// Porta verso una scheda.
pub(crate) struct Port<P> {
    card: u32,
    pub(crate) port: P,
}

pub(crate) struct Cards {
    all: Vec<Known>,
    last: u32,
    /// Quando chiedere quelle che mancano, e l'attesa successiva.
    retry: Option<(Duration, Duration)>,
}

impl Cards {
    pub(crate) fn new(resources: Resources) -> Self {
        let mut cards = Self {
            all: Vec::new(),
            last: 0,
            retry: None,
        };
        cards.add(resources);
        cards
    }

    fn add(&mut self, resources: Resources) {
        for handle in resources.into_iter().flatten() {
            let card = Card::new(Channel(handle));
            if let Ok(offers) = card.describe() {
                self.last += 1;
                self.all.push(Known {
                    number: self.last,
                    card,
                    offers,
                });
            }
        }
    }

    /// Sostituisce le schede con quelle appena ricevute, se sono di più. Restituisce falso se restano
    /// quelle di prima.
    pub(crate) fn replace(&mut self, resources: Resources) -> bool {
        if resources.iter().flatten().count() <= self.all.len() {
            return false;
        }
        self.all.clear();
        self.add(resources);
        if !self.all.is_empty() {
            self.retry = None;
        }
        true
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Vero se una scheda può farlo, oppure se quella che manca può tornare.
    pub(crate) fn can(&self, direction: Direction) -> bool {
        self.retry.is_some() || self.all.iter().any(|known| known.offers.has(direction))
    }

    pub(crate) fn channels(&self) -> impl Iterator<Item = &Handle> {
        self.all.iter().map(|known| &known.card.channel().0)
    }

    /// Toglie le schede il cui driver si è fermato: non invia messaggi di sua iniziativa, ma il suo canale
    /// si chiude.
    pub(crate) fn check(&mut self) {
        let count = self.all.len();
        self.all.retain(|known| {
            known.card.channel().receive(&mut [], NOW).err() == Some(CallError::TimedOut)
        });
        if self.all.len() < count {
            self.ask_soon();
        }
    }

    fn ask_soon(&mut self) {
        self.retry = Some((nova_rt::now(), FIRST_RETRY));
    }

    pub(crate) fn has<P>(&self, port: &Port<P>) -> bool {
        self.all.iter().any(|known| known.number == port.card)
    }

    /// Smette di usare la scheda di una porta.
    pub(crate) fn lose(&mut self, card: u32) {
        self.all.retain(|known| known.number != card);
        self.ask_soon();
    }

    /// Attesa prima della prossima richiesta, se manca una scheda.
    pub(crate) fn next_request(&self) -> Option<Duration> {
        let (at, _) = self.retry?;
        Some(at.saturating_sub(nova_rt::now()))
    }

    /// Vero se è il momento di chiedere le schede che mancano.
    pub(crate) fn take_request(&mut self) -> bool {
        let now = nova_rt::now();
        match &mut self.retry {
            Some((at, delay)) if now >= *at => {
                *at = now + *delay;
                *delay = (*delay * 2).min(LAST_RETRY);
                true
            }
            _ => false,
        }
    }

    /// Apre una porta con la prima scheda che la concede.
    fn open<P>(
        &mut self,
        direction: Direction,
        open: impl Fn(&Card) -> Result<P, CardError>,
    ) -> Option<Port<P>> {
        loop {
            let mut all = self.all.iter();
            let known = all.find(|known| known.offers.has(direction))?;
            let card = known.number;
            match retry(|| open(&known.card)) {
                Ok(port) => return Some(Port { card, port }),
                Err(Lost) => self.lose(card),
            }
        }
    }

    pub(crate) fn play(&mut self) -> Option<Port<Sender>> {
        self.open(Direction::Playback, Card::play)
    }

    pub(crate) fn record(&mut self) -> Option<Port<Receiver>> {
        self.open(Direction::Capture, Card::record)
    }

    /// Ferma la scheda di una porta non più usata.
    pub(crate) fn close<P>(&mut self, port: Port<P>, direction: Direction) {
        let number = port.card;
        drop(port);
        let mut all = self.all.iter();
        let known = all.find(|known| known.number == number);
        if known.is_some_and(|known| known.card.close(direction).is_err()) {
            self.lose(number);
        }
    }

    /// Esegue un lavoro sulla porta e, se non riesce, smette di usarne la scheda.
    pub(crate) fn with<P>(
        &mut self,
        port: &mut Option<Port<P>>,
        work: impl FnOnce(&mut P) -> Result<(), Lost>,
    ) {
        let Some(opened) = port else {
            return;
        };
        if work(&mut opened.port).is_err() {
            self.lose(opened.card);
            *port = None;
        }
    }
}

/// Il driver può non aver ancora notato la fine di chi usava la scheda prima.
fn retry<T>(mut open: impl FnMut() -> Result<T, CardError>) -> Result<T, Lost> {
    let end = nova_rt::now() + Duration::from_secs(1);
    loop {
        match open() {
            Err(CardError::Busy) if nova_rt::now() < end => {
                nova_rt::sleep(Duration::from_millis(5))?;
            }
            port => return Ok(port?),
        }
    }
}
