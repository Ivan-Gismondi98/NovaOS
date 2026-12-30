//! Uso di una scheda: cerca le reti, sceglie il punto di accesso e ristabilisce il collegamento.

use core::mem;
use core::time::Duration;

use crate::elements::{Security, Ssid};
use crate::frame::Address;
use crate::high_rates::HighRates;
use crate::keys::Credentials;
use crate::scan::{Network, Reception, Scan, probe_request};
use crate::station::{Failure, Refused, State, Station};

/// Ascolto di un canale. Gli annunci arrivano ogni decimo di secondo.
const LISTENING: Duration = Duration::from_millis(110);
/// Con un collegamento in corso si ascolta meno, e tra un canale e l'altro si torna alla propria rete.
const SHORT_LISTENING: Duration = Duration::from_millis(50);
const PAUSE: Duration = Duration::from_millis(250);
/// Attesa prima di riprovare. Raddoppia ogni volta, fino al massimo.
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);
/// Per chi chiama `tick` abbastanza spesso.
const TICK: Duration = Duration::from_millis(50);
/// Una rete che ha già accettato la password può rifiutarla una volta, per esempio mentre si riavvia.
const MAX_WRONG: u32 = 3;

/// Che cosa sta facendo la scheda.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Nessuna rete scelta.
    #[default]
    Idle,
    /// Cerca la rete scelta.
    Searching,
    /// Chiede di entrare e concorda le chiavi.
    Joining,
    Connected,
    /// La rete non si sente più o ha chiuso: si riprova tra poco.
    Waiting,
}

/// Perché l'ultimo collegamento non è riuscito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Nessuna rete vicina ha quel nome.
    NotFound,
    /// La rete ha un'altra protezione rispetto a quella attesa, o una non ammessa.
    Security,
    Link(Failure),
}

/// Una rete da usare.
#[derive(Clone, Debug)]
pub struct Choice {
    pub ssid: Ssid,
    /// Indirizzo con cui il computer si presenta a questa rete. Se è diverso per ognuna, chi ne gestisce o ne ascolta più
    /// d'una non riconosce il computer.
    pub address: Address,
    pub credentials: Credentials,
    /// La rete non dice il proprio nome: per trovarla bisogna chiamarla, e chi ascolta lo scopre.
    pub is_hidden: bool,
    /// La rete ammette WPA3: una con lo stesso nome e solo WPA2 può essere di chi vuole scoprire la password.
    pub needs_wpa3: bool,
}

struct Target {
    choice: Choice,
    /// La rete ha già accettato la password: da qui in poi si insiste.
    was_connected: bool,
    wrong: u32,
    delay: Duration,
}

struct Search {
    scan: Scan,
    /// Posizione nell'elenco dei canali.
    index: usize,
    /// Fine dell'ascolto del canale, oppure della pausa sul proprio.
    until: Duration,
    is_pausing: bool,
}

/// Una scheda, che usa una rete alla volta e vi torna da sola se il collegamento cade.
///
/// Chi la usa sintonizza la radio su [`Self::channel`], le dà l'indirizzo [`Self::address`], consegna ciò che riceve a [`Self::receive`], chiama
/// [`Self::tick`] entro [`Self::next`] e poi trasmette ciò che restituisce [`Self::transmit`].
pub struct Wireless {
    /// Indirizzo usato quando nessuna rete è in uso.
    visitor: Address,
    channels: Vec<u8>,
    high_rates: Option<HighRates>,
    station: Station,
    target: Option<Target>,
    search: Option<Search>,
    /// Domande da trasmettere sul canale appena raggiunto.
    probes: Vec<Vec<u8>>,
    networks: Vec<Network>,
    /// Ricerche concluse.
    searches: u32,
    retry: Option<Duration>,
    problem: Option<Problem>,
    /// Canale su cui la radio resta tra una richiesta e l'altra.
    last_channel: u8,
}

impl Wireless {
    /// `visitor` è l'indirizzo con cui cerca le reti; `channels` i canali su cui la scheda può trasmettere; `high_rates`
    /// ciò che sa usare di 802.11n. `None` se non ci sono canali.
    #[must_use]
    pub fn new(visitor: Address, channels: &[u8], high_rates: Option<HighRates>) -> Option<Self> {
        Some(Self {
            visitor,
            last_channel: *channels.first()?,
            channels: channels.to_vec(),
            high_rates,
            station: Station::new(visitor, high_rates),
            target: None,
            search: None,
            probes: Vec::new(),
            networks: Vec::new(),
            searches: 0,
            retry: None,
            problem: None,
        })
    }

    /// Indirizzo che la radio deve avere ora.
    #[must_use]
    pub fn address(&self) -> Address {
        let is_used = self.station.channel().is_some();
        if is_used {
            self.station.own()
        } else {
            self.visitor
        }
    }

    /// Cambia l'indirizzo con cui cerca le reti. Una ricerca in corso finisce con quello di prima.
    pub fn set_visitor(&mut self, address: Address) {
        if self.search.is_none() {
            self.visitor = address;
        }
    }

    /// Cerca le reti vicine, se non lo sta già facendo.
    pub fn search(&mut self, now: Duration) {
        if self.search.is_none() {
            self.search = Some(Search {
                scan: Scan::new(),
                index: 0,
                until: now,
                is_pausing: false,
            });
            self.visit(now);
        }
    }

    /// Reti dell'ultima ricerca conclusa, dal segnale più forte.
    #[must_use]
    pub fn networks(&self) -> &[Network] {
        &self.networks
    }

    /// Quante ricerche si sono concluse, e se ne è in corso una.
    #[must_use]
    pub fn searches(&self) -> (u32, bool) {
        (self.searches, self.search.is_some())
    }

    /// Sceglie una rete. L'esito si legge con [`Self::phase`] e [`Self::problem`].
    pub fn connect(&mut self, choice: Choice, now: Duration) {
        self.disconnect();
        self.target = Some(Target {
            choice,
            was_connected: false,
            wrong: 0,
            delay: FIRST_RETRY,
        });
        // Una ricerca già iniziata non ha chiamato la rete nascosta.
        self.search = None;
        self.search(now);
    }

    /// Lascia la rete e ne dimentica la password.
    pub fn disconnect(&mut self) {
        self.station.disconnect();
        self.target = None;
        self.retry = None;
        self.problem = None;
    }

    /// La radio è ripartita: la rete non sa più nulla di questo computer, e ci si collega di nuovo.
    pub fn restart(&mut self, now: Duration) {
        self.station.disconnect();
        self.search = None;
        self.retry = self.target.is_some().then_some(now);
    }

    /// Rete scelta.
    #[must_use]
    pub fn target(&self) -> Option<&Choice> {
        self.target.as_ref().map(|target| &target.choice)
    }

    #[must_use]
    pub fn phase(&self) -> Phase {
        match (&self.target, self.station.state()) {
            (None, _) => Phase::Idle,
            (_, State::Connected) => Phase::Connected,
            (_, State::Joining | State::Securing) => Phase::Joining,
            _ if self.retry.is_some() => Phase::Waiting,
            _ => Phase::Searching,
        }
    }

    #[must_use]
    pub fn problem(&self) -> Option<Problem> {
        self.problem
            .filter(|_| self.station.state() != State::Connected)
    }

    /// Canale su cui la radio deve trovarsi ora.
    #[must_use]
    pub fn channel(&self) -> u8 {
        match &self.search {
            Some(search) if !search.is_pausing => self.channels[search.index],
            _ => self.station.channel().unwrap_or(self.last_channel),
        }
    }

    /// Un messaggio ricevuto dalla radio. Restituisce il primo pacchetto Ethernet pronto, se era per questo
    /// computer; gli altri si leggono con [`Self::packet`].
    pub fn receive(
        &mut self,
        bytes: &[u8],
        reception: Reception,
        now: Duration,
    ) -> Option<Vec<u8>> {
        if let Some(search) = &mut self.search {
            search.scan.receive(bytes, reception);
        }
        self.station.receive(bytes, now)
    }

    /// Prossimo pacchetto Ethernet arrivato. Va chiamata finché ne restituisce, dopo [`Self::receive`] e [`Self::tick`].
    pub fn packet(&mut self) -> Option<Vec<u8>> {
        self.station.packet()
    }

    /// Prossimo messaggio da trasmettere su [`Self::channel`].
    pub fn transmit(&mut self) -> Option<Vec<u8>> {
        if let Some(probe) = self.probes.pop() {
            return Some(probe);
        }
        let is_home = self
            .station
            .channel()
            .is_none_or(|home| home == self.channel());
        if is_home {
            self.station.transmit()
        } else {
            None
        }
    }

    /// Vero se [`Self::send`] ha posto.
    #[must_use]
    pub fn has_room(&self) -> bool {
        self.station.has_room()
    }

    /// Forza del segnale della rete in uso, nell'ultima ricerca.
    #[must_use]
    pub fn signal(&self) -> Option<i8> {
        let point = self.station.access_point()?;
        let mut networks = self.networks.iter();
        networks.find_map(|network| (network.access_point == point).then_some(network.signal))
    }

    /// Prepara un pacchetto Ethernet per la rete.
    pub fn send(&mut self, packet: &[u8]) -> Result<(), Refused> {
        self.station.send(packet)
    }

    /// Tempo massimo prima della prossima chiamata a [`Self::tick`]. `None` se non c'è nulla da fare.
    #[must_use]
    pub fn next(&self, now: Duration) -> Option<Duration> {
        let search = self.search.as_ref().map(|search| search.until);
        let retry = self.retry;
        let is_active = !matches!(self.station.state(), State::Idle | State::Failed(_));
        let station = is_active.then_some(now + TICK);
        let next = [search, retry, station].into_iter().flatten().min()?;
        Some(next.saturating_sub(now))
    }

    /// Fa passare il tempo. `random` restituisce 32 byte casuali, mai usati prima, oppure `None` se per ora mancano.
    pub fn tick(&mut self, now: Duration, random: impl FnOnce() -> Option<[u8; 32]>) {
        self.station.tick(now);
        self.follow(now);
        if self.retry.is_some_and(|retry| now >= retry) {
            self.retry = None;
            self.search(now);
        }
        if self.search.as_ref().is_some_and(|it| now >= it.until) && self.advance(now) {
            self.join(now, random);
        }
    }

    /// Decide che cosa fare dopo un cambiamento del collegamento.
    fn follow(&mut self, now: Duration) {
        let Some(target) = &mut self.target else {
            return;
        };
        match self.station.state() {
            State::Connected => {
                target.was_connected = true;
                target.wrong = 0;
                target.delay = FIRST_RETRY;
            }
            State::Failed(failure) => {
                if self.retry.is_some() || self.search.is_some() {
                    return;
                }
                target.wrong += u32::from(failure == Failure::WrongPassphrase);
                let is_hopeless = target.wrong >= MAX_WRONG;
                self.fail(Problem::Link(failure), is_hopeless, now);
            }
            _ => {}
        }
    }

    /// Riprova più tardi, oppure rinuncia se la rete non ha mai funzionato.
    fn fail(&mut self, problem: Problem, is_hopeless: bool, now: Duration) {
        self.problem = Some(problem);
        let Some(target) = &mut self.target else {
            return;
        };
        if target.was_connected && !is_hopeless {
            self.retry = Some(now + target.delay);
            target.delay = (target.delay * 2).min(LAST_RETRY);
        } else {
            self.station.disconnect();
            self.target = None;
        }
    }

    /// Passa al canale successivo. Vero se la ricerca è conclusa.
    fn advance(&mut self, now: Duration) -> bool {
        let is_away = self.station.channel().is_some();
        let Some(search) = &mut self.search else {
            return false;
        };
        if search.is_pausing {
            search.is_pausing = false;
            self.visit(now);
            return false;
        }
        search.index += 1;
        if search.index < self.channels.len() {
            if is_away {
                search.is_pausing = true;
                search.until = now + PAUSE;
            } else {
                self.visit(now);
            }
            return false;
        }
        self.networks = mem::take(&mut search.scan).networks();
        self.search = None;
        self.searches = self.searches.wrapping_add(1);
        true
    }

    /// Inizia l'ascolto del canale raggiunto, e chiede alle reti di farsi sentire.
    fn visit(&mut self, now: Duration) {
        let is_away = self.station.channel().is_some();
        let own = self.address();
        if let Some(search) = &mut self.search {
            search.until = now + if is_away { SHORT_LISTENING } else { LISTENING };
            self.last_channel = self.channels[search.index];
            let choice = self.target.as_ref().map(|target| &target.choice);
            let hidden = choice.filter(|choice| choice.is_hidden);
            self.probes = vec![probe_request(own, None)];
            self.probes
                .extend(hidden.map(|choice| probe_request(own, Some(&choice.ssid))));
        }
    }

    /// Entra nella rete scelta attraverso il punto di accesso più vicino, se non è già collegato.
    fn join(&mut self, now: Duration, random: impl FnOnce() -> Option<[u8; 32]>) {
        if !matches!(self.station.state(), State::Idle | State::Failed(_)) {
            return;
        }
        let Some(target) = &mut self.target else {
            return;
        };
        let choice = &mut target.choice;
        let has_name = |network: &&Network| network.ssid.as_ref() == Some(&choice.ssid);
        let has_wpa3 = |network: &Network| network.security == Security::Wpa3;
        let knows_wpa3 =
            matches!(&choice.credentials, Credentials::Passphrase(it) if it.password.is_some());
        let is_wpa3 = self.networks.iter().filter(has_name).any(has_wpa3);
        choice.needs_wpa3 |= knows_wpa3 && is_wpa3;
        let choice = &*choice;
        let has_name = |network: &&Network| network.ssid.as_ref() == Some(&choice.ssid);
        let is_expected = |network: &&Network| match choice.credentials {
            Credentials::None => network.security == Security::Open,
            Credentials::Passphrase(_) => {
                network.security == Security::Wpa3
                    || network.security == Security::Wpa2 && !choice.needs_wpa3
            }
        };
        let mut candidates = self.networks.iter().filter(has_name).peekable();
        let problem = if candidates.peek().is_none() {
            Problem::NotFound
        } else if let Some(network) = candidates.find(is_expected) {
            let Some(random) = random() else {
                self.retry = Some(now + FIRST_RETRY);
                return;
            };
            let (ssid, credentials) = (&choice.ssid, &choice.credentials);
            if self.station.own() != choice.address {
                // Anche i numeri dei messaggi ripartono: continuando dai precedenti direbbero chi è.
                self.station = Station::new(choice.address, self.high_rates);
            }
            let joined = self
                .station
                .connect(network, ssid, credentials, random, now);
            if joined.is_ok() {
                self.last_channel = network.channel;
                return;
            }
            Problem::Security
        } else {
            Problem::Security
        };
        self.fail(problem, false, now);
    }
}
