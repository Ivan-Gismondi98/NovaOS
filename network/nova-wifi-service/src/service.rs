//! Richieste dei programmi e passaggio dei messaggi.

use std::collections::HashSet;
use std::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_ethernet::{MAX_PACKET, SLOTS};
use nova_rt::ipc::Handle;
use nova_rt::{CallError, MAX_HANDLES};
use nova_service::{Audit, MAX_MESSAGE, Manager, Reply, Request, Resources, read_group};
use nova_wifi::{
    Address, Credentials, Failure as LinkFailure, Passphrase, Phase as RadioPhase, Problem, Ssid,
    Unsupported, Wireless,
};
use nova_wifi_protocol::{
    Failure, MAX_LENGTH, Network, PROTOCOL, Phase, Reply as Answer, Request as Question, Security,
    State,
};
use zeroize::Zeroize;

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
    /// Resta anche se la radio si ferma: ripartendo torna alla stessa rete.
    wireless: Option<Wireless>,
    outlet: Outlet,
    audit: Audit,
    /// Chi ha scelto la rete, finché l'esito non è nel registro delle operazioni.
    chooser: Option<String>,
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
            wireless: None,
            outlet: Outlet::default(),
            audit: Audit::default(),
            chooser: None,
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
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, CallError> {
        let mut handles: [Option<Handle>; MAX_HANDLES] = Default::default();
        let mut share = None;
        let mut name = Vec::new();
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let result = match (client, question) {
            (_, None) => Err(Failure::Request),
            (Client::Network, Some(Question::OpenCard)) => match &self.radio {
                Some(radio) => {
                    let address = radio.address;
                    handles = self.outlet.open()?;
                    Ok(Answer::Card(address))
                }
                None => Err(Failure::NoRadio),
            },
            (Client::System, Some(Question::OpenSession(user))) => {
                share = Some(Client::Session(user.into()));
                Ok(Answer::Shared)
            }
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
            (Some(_), Some(wireless)) => wireless.next(now),
            _ => None,
        }
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        if !self.pass_messages() {
            self.radio = None;
            self.retry = (nova_rt::now(), FIRST_RETRY);
        }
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
            Some(wireless) if wireless.own() == Address(radio.address) => {
                wireless.restart(nova_rt::now());
            }
            // Un'altra scheda: la rete va scelta di nuovo.
            wireless => *wireless = Wireless::new(Address(radio.address), &radio.channels),
        }
    }

    fn answer<'a>(
        &mut self,
        user: &str,
        question: Question<'_>,
        name: &'a mut Vec<u8>,
    ) -> Result<Answer<'a>, Failure> {
        let now = nova_rt::now();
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
            Question::Connect { ssid, passphrase } => {
                let ssid = Ssid::new(ssid).ok_or(Failure::Request)?;
                let credentials = match passphrase {
                    Some(text) => {
                        let passphrase = Passphrase::new(text, &ssid);
                        Credentials::Passphrase(passphrase.ok_or(Failure::Passphrase)?)
                    }
                    None => Credentials::None,
                };
                wireless.connect(ssid, credentials, now);
                self.chooser = Some(user.into());
                Ok(Answer::Done)
            }
            Question::Disconnect => {
                wireless.disconnect();
                self.chooser = None;
                Ok(Answer::Done)
            }
            Question::State => {
                name.extend(wireless.target().into_iter().flat_map(Ssid::as_bytes));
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
            Question::OpenCard | Question::OpenSession(_) => Err(Failure::Denied),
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
            if let Some(packet) = wireless.receive(frame, reception, now) {
                outlet.send(&packet);
            }
        });
        let Ok(received) = received else {
            return false;
        };
        self.has_more = received == BATCH;
        wireless.tick(now, random);
        // La radio cambia canale solo dopo aver trasmesso ciò che era per quello di prima.
        if !radio.tune(wireless.channel()) {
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
        nova_wifi::Security::Unsupported(Unsupported::Wpa3) => Security::Wpa3,
        nova_wifi::Security::Unsupported(Unsupported::Unknown) => Security::Unknown,
    }
}
