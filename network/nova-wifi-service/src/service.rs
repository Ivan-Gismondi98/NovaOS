//! Richieste dei programmi e passaggio dei messaggi.

use std::collections::HashSet;
use std::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_ethernet::{MAX_PACKET, SLOTS};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::{CallError, MAX_HANDLES};
use nova_secrets_client::Secrets;
use nova_service::{Audit, MAX_MESSAGE, Manager, Reply, Request, Resources, read_group};
use nova_wifi::{
    Address, Choice, Credentials, Failure as LinkFailure, Passphrase, Phase as RadioPhase, Problem,
    Ssid, Unsupported, Wireless,
};
use nova_wifi_protocol::{
    Failure, MAX_LENGTH, Network, PROTOCOL, Phase, Reply as Answer, Request as Question, Saved,
    Security, State,
};
use zeroize::{Zeroize, Zeroizing};

use crate::memory::{Fresh, Memory};
use crate::outlet::Outlet;
use crate::radio::Radio;

/// Nome garantito dal gestore dei servizi.
const NETWORK_SERVICE: &str = "rete";
/// Messaggi per direzione dopo ogni attesa: le richieste non aspettano a lungo.
const BATCH: usize = SLOTS as usize;
/// Attesa prima di chiedere di nuovo una scheda. Raddoppia ogni volta, fino al massimo.
const FIRST_RETRY: Duration = Duration::from_millis(200);
const LAST_RETRY: Duration = Duration::from_secs(20);

pub struct Service {
    radio: Option<Radio>,
    /// Indirizzo dato dal costruttore all'ultima radio. Si trasmette solo alle reti per cui l'utente lo ha scelto.
    card: Option<Address>,
    /// Resta anche se la radio si ferma: ripartendo torna alla stessa rete.
    wireless: Option<Wireless>,
    outlet: Outlet,
    audit: Audit,
    /// Chi ha scelto la rete, finché l'esito non è nel registro delle operazioni.
    chooser: Option<String>,
    /// Utente della sessione aperta per ultima, e le sue reti.
    session: Option<(String, Memory)>,
    /// Password da conservare se la rete scelta la accetta.
    fresh: Option<Fresh>,
    /// Rete conservata a cui il servizio si sta collegando da solo.
    trial: Option<Ssid>,
    /// Ricerche già esaminate per scegliere una rete.
    searches: u32,
    /// Ricerche già concluse quando è stato scelto l'indirizzo per la prossima.
    visits: u32,
    /// Restano messaggi da leggere: il loro segnale è già consumato.
    has_more: bool,
    /// Quando chiedere una radio e l'attesa successiva, se manca.
    retry: (Duration, Duration),
}

/// Che cosa può fare chi possiede un canale.
pub enum Client {
    /// Avvia il sistema.
    System,
    /// Il servizio di rete.
    Network,
    /// La sessione dell'utente indicato.
    Session(String),
}

impl nova_service::Service for Service {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = CallError;

    fn start(_: &mut Manager, resources: Resources) -> Result<Self, CallError> {
        let mut service = Self {
            radio: None,
            card: None,
            wireless: None,
            outlet: Outlet::default(),
            audit: Audit::default(),
            chooser: None,
            session: None,
            fresh: None,
            trial: None,
            searches: 0,
            visits: 0,
            has_more: false,
            retry: (nova_rt::now(), FIRST_RETRY),
        };
        nova_service::Service::renew(&mut service, resources);
        Ok(service)
    }

    fn needs_resources(&mut self) -> bool {
        let now = nova_rt::now();
        let (at, delay) = self.retry;
        let is_due = self.radio.is_none() && now >= at;
        if is_due {
            self.retry = (now + delay, (delay * 2).min(LAST_RETRY));
        }
        is_due
    }

    fn renew(&mut self, [group, ..]: Resources) {
        let Some(group) = group else {
            return;
        };
        read_group(group, |driver| {
            if self.radio.is_none() {
                self.radio = Radio::open(driver);
                self.prepare();
            }
        });
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        match name {
            "" => Some(Client::System),
            NETWORK_SERVICE => Some(Client::Network),
            _ => None,
        }
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        client: &mut Client,
        mut request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, CallError> {
        let mut handles: [Option<Handle>; MAX_HANDLES] = Default::default();
        let mut share = None;
        let mut name = Vec::new();
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let result = match (client, question) {
            (_, None) => Err(Failure::Request),
            (Client::Network, Some(question @ (Question::OpenCard | Question::GetAddress))) => {
                match self.wireless.as_ref().filter(|_| self.radio.is_some()) {
                    Some(wireless) => {
                        if question == Question::OpenCard {
                            handles = self.outlet.open()?;
                        }
                        Ok(Answer::Card(wireless.address().0))
                    }
                    None => Err(Failure::NoRadio),
                }
            }
            (Client::System, Some(Question::OpenSession(user))) => {
                match request.handles[0].take() {
                    Some(secrets) => {
                        let secrets = Secrets(Channel(secrets));
                        let memory = Memory::new(secrets, nova_rt::now());
                        self.session = Some((user.into(), memory));
                        share = Some(Client::Session(user.into()));
                        Ok(Answer::Shared)
                    }
                    None => Err(Failure::Request),
                }
            }
            (Client::System, Some(Question::Share)) => match &self.session {
                Some((user, _)) => {
                    share = Some(Client::Session(user.clone()));
                    Ok(Answer::Shared)
                }
                None => Err(Failure::NotFound),
            },
            (Client::Session(user), Some(question)) => self.answer(user, question, &mut name),
            _ => Err(Failure::Denied),
        };
        let answer = result.unwrap_or_else(Answer::Refused);
        let mut data = [0; MAX_LENGTH];
        // I nomi delle reti rispettano il limite.
        let (kind, length) = answer.encode(&mut data).unwrap_or_default();
        // La richiesta può contenere una password.
        buffer[..request.length].zeroize();
        buffer[..length].copy_from_slice(&data[..length]);
        Ok(Reply {
            kind,
            length,
            share,
            handles,
        })
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let radio = self.radio.iter().flat_map(Radio::objects);
        radio.chain(self.outlet.object())
    }

    fn timeout(&mut self) -> Option<Duration> {
        if self.has_more {
            return Some(Duration::ZERO);
        }
        let now = nova_rt::now();
        match (&self.radio, &self.wireless) {
            (None, _) => Some(self.retry.0.saturating_sub(now)),
            (Some(_), Some(wireless)) => {
                let memory = self.session.as_ref().map(|(_, memory)| memory);
                let search = memory
                    .filter(|_| wireless.target().is_none())
                    .and_then(|memory| memory.wait(now));
                wireless.next(now).into_iter().chain(search).min()
            }
            _ => None,
        }
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        if !self.pass_messages() {
            self.radio = None;
            self.retry = (nova_rt::now(), FIRST_RETRY);
        }
        self.remember();
        self.tell_network();
        self.record(manager);
        Ok(())
    }
}

impl Service {
    /// Usa la radio appena trovata, con la rete scelta in precedenza se c'è.
    fn prepare(&mut self) {
        let Some(radio) = &self.radio else {
            return;
        };
        self.retry = (nova_rt::now(), FIRST_RETRY);
        match &mut self.wireless {
            Some(wireless) if self.card == Some(Address(radio.address)) => {
                wireless.restart(nova_rt::now())
            }
            // Un'altra scheda: la rete va scelta di nuovo.
            wireless => {
                *wireless = new_address()
                    .and_then(|address| Wireless::new(address, &radio.channels, radio.high_rates));
            }
        }
        self.card = Some(Address(radio.address));
    }

    fn answer<'a>(
        &mut self,
        user: &str,
        question: Question<'_>,
        name: &'a mut Vec<u8>,
    ) -> Result<Answer<'a>, Failure> {
        let now = nova_rt::now();
        // Un canale di una sessione precedente non legge né cambia le reti di chi è entrato dopo.
        let session = self.session.as_mut().filter(|(owner, _)| owner == user);
        let mut memory = session.map(|(_, memory)| memory);
        let unavailable = |_| Failure::NotSaved;
        match question {
            // Anche senza radio.
            Question::GetSaved(index) => {
                let memory = memory.ok_or(Failure::NotSaved)?;
                let list = memory.list().map_err(unavailable)?;
                let ssid = list.get(index as usize).ok_or(Failure::NotFound)?;
                name.extend(ssid.as_bytes());
                let record = memory.record(ssid).ok_or(Failure::NotSaved)?;
                return Ok(Answer::Saved(Saved {
                    ssid: name,
                    address: record.address(self.card).map(|address| address.0),
                    is_card: record.uses_card,
                }));
            }
            Question::ChooseAddress { ssid, is_card } => {
                let ssid = Ssid::new(ssid).ok_or(Failure::Request)?;
                let memory = memory.ok_or(Failure::NotSaved)?;
                let address = memory.choose_address(&ssid, is_card, self.card)?;
                let wireless = self.wireless.as_mut();
                if let Some(address) = address
                    && let Some(wireless) = wireless
                    && let Some(choice) = wireless.target().filter(|choice| choice.ssid == ssid)
                {
                    // Una scheda presenta un indirizzo alla volta: per cambiarlo si entra di nuovo.
                    let choice = Choice {
                        address,
                        ..choice.clone()
                    };
                    wireless.connect(choice, now);
                    self.chooser = Some(user.into());
                }
                return Ok(Answer::Done);
            }
            Question::Forget(ssid) => {
                let ssid = Ssid::new(ssid).ok_or(Failure::Request)?;
                let memory = memory.ok_or(Failure::NotSaved)?;
                memory.forget(&ssid).map_err(unavailable)?;
                let wireless = self.wireless.as_mut();
                let is_used = |wireless: &&mut Wireless| {
                    wireless.target().is_some_and(|choice| choice.ssid == ssid)
                };
                if let Some(wireless) = wireless.filter(is_used) {
                    wireless.disconnect();
                    self.fresh = None;
                    memory.resume(now);
                }
                return Ok(Answer::Done);
            }
            _ => {}
        }
        let wireless = self.wireless.as_mut().filter(|_| self.radio.is_some());
        let wireless = wireless.ok_or(Failure::NoRadio)?;
        match question {
            Question::Search => {
                wireless.search(now);
                Ok(Answer::Done)
            }
            Question::GetNetwork(index) => {
                let mut seen = HashSet::new();
                let mut networks = wireless
                    .networks()
                    .iter()
                    .filter(|network| network.ssid.is_none() || seen.insert(&network.ssid));
                let network = networks.nth(index as usize).ok_or(Failure::NotFound)?;
                name.extend(network.ssid.iter().flat_map(Ssid::as_bytes));
                Ok(Answer::Network(Network {
                    ssid: name,
                    signal: network.signal,
                    security: security(network.security),
                }))
            }
            Question::Connect {
                ssid,
                passphrase,
                is_hidden,
            } => {
                let ssid = Ssid::new(ssid).ok_or(Failure::Request)?;
                let credentials = match passphrase {
                    Some(text) => {
                        let passphrase = Passphrase::new(text, &ssid);
                        Credentials::Passphrase(passphrase.ok_or(Failure::Passphrase)?)
                    }
                    None => Credentials::None,
                };
                // Una rete già conservata ritrova lo stesso computer, anche se la password è cambiata.
                let known = memory.as_ref().and_then(|memory| memory.record(&ssid));
                let known = known.and_then(|record| record.address(self.card));
                let address = known.or_else(new_address).ok_or(Failure::NoRadio)?;
                if let Some(memory) = &mut memory {
                    memory.chosen(&ssid, now);
                }
                self.fresh = passphrase.map(|text| Fresh {
                    passphrase: Zeroizing::new(text.into()),
                });
                let choice = Choice {
                    ssid,
                    address,
                    credentials,
                    is_hidden,
                    needs_wpa3: false,
                };
                wireless.connect(choice, now);
                self.trial = None;
                self.chooser = Some(user.into());
                Ok(Answer::Done)
            }
            Question::ConnectSaved(ssid) => {
                let ssid = Ssid::new(ssid).ok_or(Failure::Request)?;
                let memory = memory.ok_or(Failure::NotSaved)?;
                let choice = self.card.and_then(|card| memory.load(&ssid, card));
                let choice = choice.ok_or(Failure::NotSaved)?;
                memory.chosen(&ssid, now);
                self.fresh = None;
                wireless.connect(choice, now);
                self.trial = None;
                self.chooser = Some(user.into());
                Ok(Answer::Done)
            }
            Question::Disconnect => {
                wireless.disconnect();
                if let Some(memory) = &mut memory {
                    memory.stop();
                }
                self.fresh = None;
                self.chooser = None;
                Ok(Answer::Done)
            }
            Question::State => {
                let target = wireless.target();
                name.extend(target.iter().flat_map(|choice| choice.ssid.as_bytes()));
                let (searches, is_searching) = wireless.searches();
                Ok(Answer::State(State {
                    phase: phase(wireless.phase()),
                    failure: wireless.problem().map(failure),
                    signal: wireless.signal(),
                    searches,
                    is_searching,
                    ssid: name,
                }))
            }
            Question::OpenCard
            | Question::GetAddress
            | Question::OpenSession(_)
            | Question::Share
            | Question::GetSaved(_)
            | Question::ChooseAddress { .. }
            | Question::Forget(_) => Err(Failure::Denied),
        }
    }

    /// Passa i messaggi in entrambe le direzioni. Falso se la radio non è più utilizzabile.
    fn pass_messages(&mut self) -> bool {
        self.has_more = false;
        let (Some(radio), Some(wireless)) = (&mut self.radio, &mut self.wireless) else {
            return true;
        };
        if !radio.is_alive() {
            return false;
        }
        let now = nova_rt::now();
        let outlet = &mut self.outlet;
        let received = radio.receive(BATCH, |frame, reception| {
            let mut packet = wireless.receive(frame, reception, now);
            // Un messaggio può sbloccarne altri, arrivati prima.
            while let Some(ready) = packet {
                outlet.send(&ready);
                packet = wireless.packet();
            }
        });
        let Ok(received) = received else {
            return false;
        };
        self.has_more = received == BATCH;
        wireless.tick(now, random);
        while let Some(packet) = wireless.packet() {
            outlet.send(&packet);
        }
        let (visits, _) = wireless.searches();
        if visits != self.visits
            && let Some(address) = new_address()
        {
            // Due ricerche non devono dire di venire dallo stesso computer.
            wireless.set_visitor(address);
            self.visits = visits;
        }
        // La radio cambia canale e indirizzo solo dopo aver trasmesso ciò che era per quello di prima.
        if !radio.tune(wireless.channel()) || !radio.set_address(wireless.address().0) {
            return false;
        }
        let mut packet = [0; MAX_PACKET];
        loop {
            match radio.has_room() {
                // Il driver avvisa quando legge.
                Ok(false) => break,
                Ok(true) => {}
                Err(_) => return false,
            }
            if let Some(frame) = wireless.transmit() {
                if radio.send(&frame).is_err() {
                    return false;
                }
            } else if wireless.has_room()
                && let Some(packet) = outlet.receive(&mut packet)
            {
                // Senza una rete, o con un mittente sbagliato, il pacchetto va perso.
                let _ = wireless.send(packet);
            } else {
                break;
            }
        }
        radio.notify().is_ok()
    }

    /// Conserva la rete che ha accettato la password e, se nessuna è in uso, torna a una conservata.
    fn remember(&mut self) {
        let (Some(wireless), Some((user, memory))) = (&mut self.wireless, &mut self.session) else {
            return;
        };
        if wireless.phase() == RadioPhase::Connected {
            // Da qui si sa anche se la rete ammette WPA3.
            if let (Some(fresh), Some(choice)) = (self.fresh.take(), wireless.target()) {
                memory.save(choice, fresh);
            }
            self.trial = None;
            return;
        }
        if self.radio.is_none() || wireless.target().is_some() {
            return;
        }
        if let Some(ssid) = self.trial.take()
            && wireless.problem() == Some(Problem::Link(LinkFailure::WrongPassphrase))
        {
            memory.refuse(ssid);
        }
        let now = nova_rt::now();
        let (searches, is_searching) = wireless.searches();
        if !is_searching && searches != self.searches {
            self.searches = searches;
            if let Some(card) = self.card
                && let Some(choice) = memory.choose(wireless.networks(), card)
            {
                self.trial = Some(choice.ssid.clone());
                self.chooser = Some(user.clone());
                wireless.connect(choice, now);
                return;
            }
        }
        if memory.must_search(now) {
            wireless.search(now);
        }
    }

    /// Il cavo della scheda offerta al servizio di rete segue la rete.
    fn tell_network(&mut self) {
        let is_connected = self.radio.is_some() && self.is_connected();
        self.outlet.set_connected(is_connected);
        self.outlet.notify();
    }

    fn is_connected(&self) -> bool {
        self.wireless
            .as_ref()
            .is_some_and(|wireless| wireless.phase() == RadioPhase::Connected)
    }

    /// Il registro delle operazioni riceve chi ha scelto una rete e con quale esito, non quale rete.
    fn record(&mut self, manager: &mut Manager) {
        let phase = self.wireless.as_ref().map(Wireless::phase);
        let outcome = match phase {
            Some(RadioPhase::Connected) => Outcome::Success,
            Some(RadioPhase::Idle) => Outcome::Failure,
            _ => return,
        };
        if let Some(user) = self.chooser.take() {
            self.audit.record(manager, "wifi-collegata", &user, outcome);
        }
    }
}

fn random() -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    nova_rt::random(&mut bytes).ok()?;
    Some(bytes)
}

pub(crate) fn new_address() -> Option<Address> {
    let mut bytes = [0; 6];
    nova_rt::random(&mut bytes).ok()?;
    Some(Address::local(bytes))
}

fn phase(phase: RadioPhase) -> Phase {
    match phase {
        RadioPhase::Idle => Phase::Idle,
        RadioPhase::Searching => Phase::Searching,
        RadioPhase::Joining => Phase::Joining,
        RadioPhase::Connected => Phase::Connected,
        RadioPhase::Waiting => Phase::Waiting,
    }
}

fn failure(problem: Problem) -> Failure {
    match problem {
        Problem::NotFound => Failure::NotFound,
        Problem::Security => Failure::Security,
        Problem::Link(LinkFailure::Silence) => Failure::Silence,
        Problem::Link(LinkFailure::WrongPassphrase) => Failure::WrongPassphrase,
        Problem::Link(LinkFailure::Rejected(_)) => Failure::Rejected,
        Problem::Link(LinkFailure::Closed(_)) => Failure::Closed,
        Problem::Link(LinkFailure::Tampered) => Failure::Tampered,
    }
}

fn security(security: nova_wifi::Security) -> Security {
    match security {
        nova_wifi::Security::Open => Security::Open,
        nova_wifi::Security::Wpa2 => Security::Wpa2,
        nova_wifi::Security::Unsupported(Unsupported::Obsolete) => Security::Obsolete,
        nova_wifi::Security::Unsupported(Unsupported::Enterprise) => Security::Enterprise,
        nova_wifi::Security::Wpa3 => Security::Wpa3,
        nova_wifi::Security::Unsupported(Unsupported::Unknown) => Security::Unknown,
    }
}
