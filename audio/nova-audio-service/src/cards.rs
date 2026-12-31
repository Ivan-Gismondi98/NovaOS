//! Schede audio in uso. Quando una si ferma si passa a un'altra, e intanto se ne chiedono di nuove.
//!
//! Quelle USB si prendono dai loro driver appena vengono collegate, e hanno la precedenza sulle altre.

use alloc::vec::Vec;
use core::time::Duration;

use nova_audio_protocol::{AUTOMATIC, Device, Use};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_service::{Resources, read_group};
use nova_sound::{Broken, Description, Direction, Name, removable};
use nova_sound_port::{Card, CardError, Receiver, Sender};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Attesa prima di chiedere di nuovo le schede. Raddoppia ogni volta, fino al massimo.
const FIRST_RETRY: Duration = Duration::from_millis(200);
const LAST_RETRY: Duration = Duration::from_secs(20);
/// Tempo concesso a un driver per consegnare una scheda.
const TAKE_TIMEOUT: Option<Duration> = Some(Duration::from_secs(1));
/// Schede USB usate insieme, al massimo. Il servizio attende anche sui loro canali.
const MAX_REMOVABLE: usize = 4;
/// Driver USB, al massimo.
const MAX_SOURCES: usize = 6;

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
    name: Name,
    /// Consegnata da una [`Source`].
    is_removable: bool,
}

/// Driver che consegna le schede collegate a computer acceso.
struct Source {
    channel: Channel,
    /// Segnalato quando ce n'è una nuova.
    event: Event,
}

impl Source {
    /// Il canale è già limitato alle schede audio.
    fn new(channel: Channel) -> Option<Self> {
        let received = ask(&channel, removable::WATCH).ok()?;
        let [event, ..] = received.handles;
        let event = event.filter(|_| received.kind == removable::WATCHING)?;
        Some(Self {
            channel,
            event: Event(event),
        })
    }

    /// Una scheda che nessuno sta usando. Un errore riguarda il driver.
    fn take(&self) -> Result<Option<Card>, CallError> {
        let [card, ..] = ask(&self.channel, removable::TAKE)?.handles;
        Ok(card.map(|card| Card::new(Channel(card))))
    }
}

fn ask(source: &Channel, kind: u32) -> Result<Received, CallError> {
    let mut message = Message {
        protocol: removable::PROTOCOL,
        kind,
        ..Message::default()
    };
    source.send(&mut message, NOW)?;
    source.receive(&mut [], TAKE_TIMEOUT)
}

/// Porta verso una scheda.
pub(crate) struct Port<P> {
    card: u32,
    pub(crate) port: P,
}

/// Le schede del computer, non quelle USB.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fixed {
    Present,
    /// Una si è fermata e può tornare: intanto i programmi continuano a suonare.
    Stopped,
    /// Non ce n'è mai stata una. Il driver può tardare, o la scheda venire collegata in seguito.
    Absent,
}

pub(crate) struct Cards {
    /// Dalla preferita: prima quelle USB, dall'ultima collegata.
    all: Vec<Known>,
    last: u32,
    /// Schede scelte da chi controlla l'audio, nell'ordine di [`Direction`]. [`AUTOMATIC`] se non c'è una scelta.
    chosen: [u32; 2],
    sources: Vec<Source>,
    /// Driver USB del computer, che possono non essere ancora pronti.
    expected: usize,
    fixed: Fixed,
    /// Quando chiedere ciò che manca, e l'attesa successiva.
    retry: Option<(Duration, Duration)>,
}

impl Cards {
    pub(crate) fn new(resources: Resources) -> Self {
        let mut cards = Self {
            all: Vec::new(),
            last: 0,
            chosen: [AUTOMATIC; 2],
            sources: Vec::new(),
            expected: 0,
            fixed: Fixed::Present,
            retry: None,
        };
        cards.give(resources);
        if cards.all.is_empty() && !cards.is_incomplete() {
            cards.fixed = Fixed::Absent;
            cards.ask_soon();
        }
        cards
    }

    fn add(&mut self, card: Card, is_removable: bool) {
        // Una scheda che non risponde è già stata tolta o si è fermata.
        let (Ok(offers), Ok(name)) = (card.describe(), card.name()) else {
            return;
        };
        self.last += 1;
        let place = if is_removable { 0 } else { self.all.len() };
        let known = Known {
            number: self.last,
            card,
            offers,
            name,
            is_removable,
        };
        self.all.insert(place, known);
    }

    /// Risorse del servizio, all'avvio o dopo una richiesta di [`Self::take_request`]. I driver USB si aggiungono a
    /// quelli già noti, mentre le schede sostituiscono quelle di prima, se sono di più.
    pub(crate) fn give(&mut self, resources: Resources) {
        let [sources, cards @ ..] = resources;
        if let Some(group) = sources {
            let sources = &mut self.sources;
            let count = read_group(group, |channel| {
                if sources.len() < MAX_SOURCES {
                    sources.extend(Source::new(channel));
                }
            });
            self.expected = usize::from(count).min(MAX_SOURCES);
        }
        let fixed = self.all.iter().filter(|known| !known.is_removable).count();
        if cards.iter().flatten().count() > fixed {
            self.all.retain(|known| known.is_removable);
            for card in cards.into_iter().flatten() {
                self.add(Card::new(Channel(card)), false);
            }
            self.forget_choices();
            self.fixed = Fixed::Present;
        }
        for index in (0..self.sources.len()).rev() {
            self.collect(index);
        }
        if self.is_incomplete() && self.retry.is_none() {
            self.ask_soon();
        }
    }

    /// Prende da un driver le schede nuove, finché c'è posto.
    fn collect(&mut self, source: usize) {
        while self.all.iter().filter(|known| known.is_removable).count() < MAX_REMOVABLE {
            match self.sources[source].take() {
                Ok(Some(card)) => self.add(card, true),
                Ok(None) => break,
                Err(_) => {
                    self.sources.remove(source);
                    self.ask_soon();
                    break;
                }
            }
        }
    }

    /// Manca una scheda del computer o un driver USB.
    fn is_incomplete(&self) -> bool {
        self.fixed != Fixed::Present || self.sources.len() < self.expected
    }

    /// Uno per ogni driver USB: vedere [`Self::signaled`].
    pub(crate) fn events(&self) -> impl Iterator<Item = &Handle> {
        self.sources.iter().map(|source| &source.event.0)
    }

    /// È stato segnalato l'evento in questa posizione, se è uno di [`Self::events`].
    pub(crate) fn signaled(&mut self, event: usize) {
        if event < self.sources.len() {
            self.collect(event);
        }
    }

    /// Vero se una scheda può farlo, oppure se quella che manca può tornare.
    pub(crate) fn can(&self, direction: Direction) -> bool {
        let can_return = self.can_return() || self.sources.len() < self.expected;
        can_return || self.all.iter().any(|known| known.offers.has(direction))
    }

    pub(crate) fn channels(&self) -> impl Iterator<Item = &Handle> {
        let cards = self.all.iter().map(|known| &known.card.channel().0);
        cards.chain(self.sources.iter().map(|source| &source.channel.0))
    }

    /// Toglie le schede scollegate e ciò il cui driver si è fermato: un driver non invia messaggi di sua iniziativa, ma
    /// il suo canale si chiude.
    pub(crate) fn check(&mut self) {
        let is_open =
            |channel: &Channel| channel.receive(&mut [], NOW).err() == Some(CallError::TimedOut);
        let count = self.sources.len();
        self.sources.retain(|source| is_open(&source.channel));
        if self.sources.len() < count {
            self.ask_soon();
        }
        while let Some(lost) = self.all.iter().find(|known| !is_open(known.card.channel())) {
            self.lose(lost.number);
        }
    }

    fn ask_soon(&mut self) {
        self.retry = Some((nova_rt::now(), FIRST_RETRY));
    }

    /// Scheda da usare: quella scelta, altrimenti la prima adatta.
    fn best(&self, direction: Direction) -> Option<&Known> {
        let suitable = || self.all.iter().filter(|known| known.offers.has(direction));
        let chosen = self.chosen[direction as usize];
        let chosen = suitable().find(|known| known.number == chosen);
        chosen.or_else(|| suitable().next())
    }

    /// Falso se la scheda non c'è, o non ha questa direzione.
    pub(crate) fn choose(&mut self, direction: Direction, number: u32) -> bool {
        let mut all = self.all.iter();
        let is_valid = number == AUTOMATIC
            || all.any(|known| known.number == number && known.offers.has(direction));
        if is_valid {
            self.chosen[direction as usize] = number;
        }
        is_valid
    }

    /// Una scheda tolta non torna con lo stesso numero.
    fn forget_choices(&mut self) {
        for chosen in &mut self.chosen {
            if !self.all.iter().any(|known| known.number == *chosen) {
                *chosen = AUTOMATIC;
            }
        }
    }

    pub(crate) fn describe(&self, position: usize) -> Option<Device> {
        let known = self.all.get(position)?;
        let used = |direction| {
            let is_used = self
                .best(direction)
                .is_some_and(|best| best.number == known.number);
            match (known.offers.has(direction), is_used) {
                (false, _) => Use::Absent,
                (true, false) => Use::Available,
                (true, true) if self.chosen[direction as usize] == known.number => Use::Chosen,
                (true, true) => Use::Automatic,
            }
        };
        Some(Device {
            number: known.number,
            playback: used(Direction::Playback),
            capture: used(Direction::Capture),
            is_removable: known.is_removable,
            name: known.name,
        })
    }

    /// Lascia una porta la cui scheda non c'è più, oppure non è più la preferita.
    pub(crate) fn keep_best<P>(&mut self, port: &mut Option<Port<P>>, direction: Direction) {
        let best = self.best(direction).map(|known| known.number);
        if let Some(port) = port.take_if(|port| Some(port.card) != best) {
            self.close(port, direction);
        }
    }

    /// Smette di usare la scheda di una porta.
    pub(crate) fn lose(&mut self, card: u32) {
        let Some(place) = self.all.iter().position(|known| known.number == card) else {
            return;
        };
        let lost = self.all.remove(place);
        self.forget_choices();
        if lost.is_removable {
            // Se è ancora collegata si può riprendere, ma non di continuo: potrebbe essere difettosa.
            let at = nova_rt::now() + FIRST_RETRY;
            self.retry.get_or_insert((at, FIRST_RETRY));
        } else {
            self.fixed = Fixed::Stopped;
            self.ask_soon();
        }
    }

    /// Una scheda del computer si è fermata, per esempio perché il computer si è sospeso, e può tornare.
    pub(crate) fn can_return(&self) -> bool {
        self.fixed == Fixed::Stopped
    }

    /// Qualcuno vuole suonare: la scheda che si è fermata si chiede di nuovo senza attendere oltre.
    pub(crate) fn hurry(&mut self) {
        if self.can_return() {
            let soon = nova_rt::now() + FIRST_RETRY;
            let at = self.retry.map_or(soon, |(at, _)| at.min(soon));
            self.retry = Some((at, FIRST_RETRY));
        }
    }

    /// Attesa prima della prossima richiesta, se manca qualcosa.
    pub(crate) fn next_request(&self) -> Option<Duration> {
        let (at, _) = self.retry?;
        Some(at.saturating_sub(nova_rt::now()))
    }

    /// Vero se è il momento di chiedere le risorse che mancano.
    pub(crate) fn take_request(&mut self) -> bool {
        let now = nova_rt::now();
        let Some((_, delay)) = self.retry.filter(|(at, _)| now >= *at) else {
            return false;
        };
        for index in (0..self.sources.len()).rev() {
            self.collect(index);
        }
        let is_incomplete = self.is_incomplete();
        self.retry = is_incomplete.then(|| (now + delay, (delay * 2).min(LAST_RETRY)));
        is_incomplete
    }

    /// Apre una porta con la prima scheda che la concede.
    fn open<P>(
        &mut self,
        direction: Direction,
        open: impl Fn(&Card) -> Result<P, CardError>,
    ) -> Option<Port<P>> {
        loop {
            let known = self.best(direction)?;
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
