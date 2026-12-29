//! Collegamento a una rete e passaggio dei dati.

use core::time::Duration;
use std::collections::VecDeque;

use crate::cipher::{Receiver, Sender, key_index};
use crate::elements::{BASIC_RATES, EXTENDED_RATES, MORE_RATES, RATES, SSID, Ssid, push, request};
use crate::frame::{
    Address, DATA, FROM_NETWORK, Frame, KEY_MESSAGES, MANAGEMENT, MAX_ETHERNET, TO_NETWORK,
    decapsulate, encapsulate, ethernet, header, management,
};
use crate::handshake::{GroupKey, Handshake, Step};
use crate::keys::Credentials;
use crate::scan::{Network, Reception};

const JOIN_REQUEST: u16 = 0;
const JOIN_RESPONSE: u16 = 1;
const DISASSOCIATION: u16 = 10;
const AUTHENTICATION: u16 = 11;
const DEAUTHENTICATION: u16 = 12;

/// Rete, breve attesa tra i messaggi e, se serve, cifratura.
const FEATURES: u16 = 0x0401;
const HAS_PRIVACY: u16 = 0x0010;
/// Ogni quanti annunci ci si fa sentire: si resta sempre in ascolto.
const LISTEN_INTERVAL: u16 = 1;

/// La rete se ne va perché l'accordo sulle chiavi non riesce.
const WRONG_KEYS: [u16; 2] = [2, 15];
const LEAVING: u16 = 3;
const DIFFERENT_NETWORK: u16 = 17;

const ANSWER_TIME: Duration = Duration::from_millis(250);
const ATTEMPTS: u32 = 4;
/// `hostapd` ripete ogni messaggio delle chiavi per circa quattro secondi.
const KEYS_TIME: Duration = Duration::from_secs(5);
/// Gli annunci arrivano dieci volte al secondo.
const SILENCE: Duration = Duration::from_secs(10);
/// Messaggi pronti e non ancora trasmessi.
const MAX_WAITING: usize = 64;

/// A che punto è il collegamento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Mai iniziato, oppure chiuso con `disconnect`.
    Idle,
    /// La rete non ha ancora accettato il computer.
    Joining,
    /// Si concordano le chiavi: i dati non passano ancora.
    Securing,
    Connected,
    Failed(Failure),
}

/// Perché un collegamento non è riuscito o si è chiuso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// La rete non risponde o non si sente più.
    Silence,
    /// Quasi certamente la password è sbagliata: la rete non lo dice in modo esplicito.
    WrongPassphrase,
    /// La rete ha rifiutato, con il motivo di 802.11.
    Rejected(u16),
    /// La rete ha chiuso il collegamento, con il motivo di 802.11.
    Closed(u16),
    /// La sicurezza annunciata non è quella confermata con le chiavi: possibile attacco.
    Tampered,
}

/// Perché una richiesta non si può eseguire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// La rete ha un'altra protezione rispetto alla password data, o una non ammessa.
    Security,
    /// Il nome non è quello annunciato.
    Name,
    NotConnected,
    /// Troppi messaggi in attesa.
    Full,
    /// Pacchetto non valido o con un mittente diverso da questo computer.
    Packet,
}

/// Questo computer, verso una rete alla volta.
///
/// Dopo ogni `connect`, `receive`, `tick` o `send` si trasmette ciò che restituisce `transmit`.
/// `tick` va chiamato almeno dieci volte al secondo.
pub struct Station {
    own: Address,
    state: State,
    link: Option<Link>,
    waiting: VecDeque<Vec<u8>>,
    number: u16,
}

/// Collegamento con un punto di accesso.
struct Link {
    access_point: Address,
    ssid: Ssid,
    channel: u8,
    is_accepted: bool,
    attempts: u32,
    deadline: Duration,
    last_heard: Duration,
    handshake: Option<Handshake>,
    /// Si è risposto al primo messaggio delle chiavi: da qui un rifiuto indica la password.
    has_answered: bool,
    sender: Option<Sender>,
    receiver: Option<Receiver>,
    groups: [Option<Receiver>; 4],
}

impl Station {
    /// `own` è l'indirizzo della scheda.
    #[must_use]
    pub fn new(own: Address) -> Self {
        Self {
            own,
            state: State::Idle,
            link: None,
            waiting: VecDeque::new(),
            number: 0,
        }
    }

    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    /// Canale della rete in uso.
    #[must_use]
    pub fn channel(&self) -> Option<u8> {
        self.link.as_ref().map(|link| link.channel)
    }

    /// Punto di accesso in uso.
    #[must_use]
    pub fn access_point(&self) -> Option<Address> {
        self.link.as_ref().map(|link| link.access_point)
    }

    /// Vero se si può preparare un altro pacchetto.
    #[must_use]
    pub fn has_room(&self) -> bool {
        self.waiting.len() < MAX_WAITING
    }

    /// Inizia un collegamento e chiude quello in corso. `random` sono 32 byte casuali, mai usati
    /// prima: con numeri prevedibili la cifratura non protegge.
    pub fn connect(
        &mut self,
        network: &Network,
        ssid: &Ssid,
        credentials: &Credentials,
        random: [u8; 32],
        now: Duration,
    ) -> Result<(), Refused> {
        if network.ssid.as_ref().is_some_and(|name| name != ssid) {
            return Err(Refused::Name);
        }
        let handshake = match (credentials, network.security, network.agreement) {
            (Credentials::None, crate::Security::Open, _) => None,
            (Credentials::Passphrase(passphrase), crate::Security::Wpa2, Some(agreement)) => {
                Some(Handshake {
                    agreement,
                    passphrase: passphrase.clone(),
                    own: self.own,
                    access_point: network.access_point,
                    request: request(agreement),
                    announced: network.rsn.clone(),
                    nonce: random,
                    keys: None,
                    counter: None,
                })
            }
            // Una rete aperta con lo stesso nome non deve prendere il posto di quella protetta.
            _ => return Err(Refused::Security),
        };
        self.disconnect();
        self.state = State::Joining;
        self.link = Some(Link {
            access_point: network.access_point,
            ssid: ssid.clone(),
            channel: network.channel,
            is_accepted: false,
            attempts: 0,
            deadline: now,
            last_heard: now,
            handshake,
            has_answered: false,
            sender: None,
            receiver: None,
            groups: [const { None }; 4],
        });
        self.tick(now);
        Ok(())
    }

    /// Chiude il collegamento e azzera le chiavi.
    pub fn disconnect(&mut self) {
        self.close(LEAVING, State::Idle);
    }

    /// Prossimo messaggio da trasmettere.
    pub fn transmit(&mut self) -> Option<Vec<u8>> {
        self.waiting.pop_front()
    }

    /// Fa passare il tempo: ripete le richieste senza risposta e si accorge del silenzio.
    pub fn tick(&mut self, now: Duration) {
        let Some(link) = &mut self.link else {
            return;
        };
        match self.state {
            State::Joining if now >= link.deadline => {
                if link.attempts == ATTEMPTS {
                    return self.close(LEAVING, State::Failed(Failure::Silence));
                }
                link.attempts += 1;
                link.deadline = now + ANSWER_TIME;
                let bytes = if link.is_accepted {
                    self.join_request()
                } else {
                    self.authentication()
                };
                self.waiting.extend(bytes);
            }
            State::Securing if now >= link.deadline => {
                let failure = if link.has_answered {
                    Failure::WrongPassphrase
                } else {
                    Failure::Silence
                };
                self.close(LEAVING, State::Failed(failure));
            }
            State::Connected if now >= link.last_heard + SILENCE => {
                self.close(LEAVING, State::Failed(Failure::Silence));
            }
            _ => {}
        }
    }

    /// Un messaggio ricevuto dalla radio. Restituisce il pacchetto Ethernet che contiene, se è per
    /// questo computer e la rete lo ha protetto come concordato.
    pub fn receive(&mut self, bytes: &[u8], now: Duration) -> Option<Vec<u8>> {
        let frame = Frame::parse(bytes)?;
        let link = self.link.as_mut()?;
        let is_for_us = frame.receiver == self.own || frame.receiver.is_group();
        if frame.transmitter != link.access_point || !is_for_us {
            return None;
        }
        match frame.kind() {
            MANAGEMENT => {
                self.manage(&frame, now);
                None
            }
            DATA => self.data(&frame, now),
            _ => None,
        }
    }

    /// Prepara un pacchetto Ethernet per la rete.
    pub fn send(&mut self, packet: &[u8]) -> Result<(), Refused> {
        if self.state != State::Connected {
            return Err(Refused::NotConnected);
        }
        if !self.has_room() {
            return Err(Refused::Full);
        }
        let parsed = packet
            .split_first_chunk::<14>()
            .filter(|_| packet.len() <= MAX_ETHERNET);
        let Some((start, payload)) = parsed else {
            return Err(Refused::Packet);
        };
        let [to @ .., _, _, _, _, _, _, _, _] = start;
        let kind = [start[12], start[13]];
        // I messaggi delle chiavi li scrive solo questo modulo.
        if start[6..12] != self.own.0 || u16::from_be_bytes(kind) < 0x600 || kind == KEY_MESSAGES {
            return Err(Refused::Packet);
        }
        self.send_data(Address(*to), kind, payload, true)
            .ok_or(Refused::NotConnected)
    }

    /// Accoda dati per la rete, cifrati se richiesto e se la rete è protetta.
    fn send_data(
        &mut self,
        to: Address,
        kind: [u8; 2],
        payload: &[u8],
        encrypts: bool,
    ) -> Option<()> {
        let number = self.next_number();
        let link = self.link.as_mut()?;
        let mut bytes = header(
            DATA << 2 | TO_NETWORK,
            [link.access_point, self.own, to],
            number,
        );
        let body = encapsulate(kind, payload);
        if encrypts && link.handshake.is_some() {
            bytes = link.sender.as_mut()?.seal(bytes, &body)?;
        } else {
            bytes.extend(body);
        }
        self.waiting.push_back(bytes);
        Some(())
    }

    fn manage(&mut self, frame: &Frame<'_>, now: Duration) {
        let Some(link) = &mut self.link else {
            return;
        };
        let word = |at: usize| {
            frame
                .body
                .get(at..at + 2)
                .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        };
        match (frame.subtype(), self.state) {
            (AUTHENTICATION, State::Joining) if !link.is_accepted => {
                // Metodo aperto, seconda risposta: la password si verifica dopo, con le chiavi.
                let (Some(0), Some(2), Some(status)) = (word(0), word(2), word(4)) else {
                    return;
                };
                if status != 0 {
                    return self.close(LEAVING, State::Failed(Failure::Rejected(status)));
                }
                link.is_accepted = true;
                link.attempts = 0;
                link.deadline = now;
                self.tick(now);
            }
            (JOIN_RESPONSE, State::Joining) if link.is_accepted => {
                let (Some(status), Some(_)) = (word(2), word(4)) else {
                    return;
                };
                if status != 0 {
                    return self.close(LEAVING, State::Failed(Failure::Rejected(status)));
                }
                link.last_heard = now;
                link.deadline = now + KEYS_TIME;
                self.state = if link.handshake.is_some() {
                    State::Securing
                } else {
                    State::Connected
                };
            }
            (DEAUTHENTICATION | DISASSOCIATION, state) => {
                let Some(reason) = word(0) else {
                    return;
                };
                let is_wrong =
                    state == State::Securing && link.has_answered && WRONG_KEYS.contains(&reason);
                // La rete ha già chiuso: non serve salutare.
                self.forget(State::Failed(if is_wrong {
                    Failure::WrongPassphrase
                } else {
                    Failure::Closed(reason)
                }));
            }
            _ => {
                let any = Reception {
                    channel: link.channel,
                    signal: 0,
                };
                let is_same_network = Network::parse(frame, any)
                    .is_some_and(|network| network.ssid.is_none_or(|name| name == link.ssid));
                if is_same_network {
                    link.last_heard = now;
                }
            }
        }
    }

    fn data(&mut self, frame: &Frame<'_>, now: Duration) -> Option<Vec<u8>> {
        let link = self.link.as_mut()?;
        // I tipi oltre il primo non hanno contenuto; con la priorità si aggiunge il bit 8.
        let is_plain_data = frame.subtype() & 7 == 0;
        let is_ours = frame.third == self.own;
        if !matches!(self.state, State::Securing | State::Connected)
            || !is_plain_data
            || frame.control & (TO_NETWORK | FROM_NETWORK) != FROM_NETWORK
            || frame.is_aggregate()
            || is_ours
        {
            return None;
        }
        let was_encrypted = frame.is_protected();
        let opened;
        let body = if was_encrypted {
            let index = key_index(frame.body)?;
            // A ciascuna chiave solo i propri messaggi: chi conosce quella di gruppo non può
            // scrivere a un solo computer.
            let receiver = if frame.receiver.is_group() {
                link.groups[index].as_mut()?
            } else {
                link.receiver.as_mut().filter(|_| index == 0)?
            };
            opened = receiver.open(frame)?;
            link.last_heard = now;
            &opened[..]
        } else {
            frame.body
        };
        let (kind, payload) = decapsulate(body)?;
        if kind == KEY_MESSAGES {
            let is_for_one = !frame.receiver.is_group();
            if is_for_one && frame.third == link.access_point {
                self.agree(payload, was_encrypted, now);
            }
            return None;
        }
        let is_allowed = was_encrypted || link.handshake.is_none();
        if self.state != State::Connected || !is_allowed {
            return None;
        }
        link.last_heard = now;
        ethernet(frame.receiver, frame.third, kind, payload)
    }

    /// Un messaggio delle chiavi. La risposta parte cifrata solo se lo era la domanda: una rete che
    /// ripete la terza richiesta non usa ancora le chiavi e non la leggerebbe.
    fn agree(&mut self, payload: &[u8], was_encrypted: bool, now: Duration) {
        let Some(link) = &mut self.link else {
            return;
        };
        let Some(handshake) = &mut link.handshake else {
            return;
        };
        let access_point = link.access_point;
        match handshake.receive(payload, was_encrypted) {
            Step::Ignored => {}
            Step::Answer(answer) => {
                link.has_answered = true;
                self.answer(access_point, &answer, was_encrypted);
            }
            Step::Done {
                answer,
                traffic,
                group,
            } => {
                link.sender = Some(Sender::new(&traffic));
                link.receiver = Some(Receiver::new(traffic, 0));
                link.install(group);
                link.last_heard = now;
                self.state = State::Connected;
                self.answer(access_point, &answer, false);
            }
            Step::NewGroup { answer, group } => {
                link.install(group);
                self.answer(access_point, &answer, true);
            }
            Step::Mismatch => {
                self.close(DIFFERENT_NETWORK, State::Failed(Failure::Tampered));
            }
        }
    }

    fn answer(&mut self, access_point: Address, answer: &[u8], encrypts: bool) {
        if self.waiting.len() < MAX_WAITING {
            self.send_data(access_point, KEY_MESSAGES, answer, encrypts);
        }
    }

    fn authentication(&mut self) -> Option<Vec<u8>> {
        let number = self.next_number();
        let access_point = self.link.as_ref()?.access_point;
        let mut bytes = management(AUTHENTICATION, access_point, self.own, number);
        // Metodo aperto, primo messaggio, nessun errore.
        for word in [0u16, 1, 0] {
            bytes.extend(word.to_le_bytes());
        }
        Some(bytes)
    }

    fn join_request(&mut self) -> Option<Vec<u8>> {
        let number = self.next_number();
        let link = self.link.as_ref()?;
        let mut bytes = management(JOIN_REQUEST, link.access_point, self.own, number);
        let privacy = link.handshake.as_ref().map_or(0, |_| HAS_PRIVACY);
        bytes.extend((FEATURES | privacy).to_le_bytes());
        bytes.extend(LISTEN_INTERVAL.to_le_bytes());
        push(&mut bytes, SSID, link.ssid.as_bytes());
        push(&mut bytes, RATES, &BASIC_RATES);
        push(&mut bytes, MORE_RATES, &EXTENDED_RATES);
        if let Some(handshake) = &link.handshake {
            bytes.extend(&handshake.request);
        }
        Some(bytes)
    }

    fn close(&mut self, reason: u16, state: State) {
        if let Some(access_point) = self.link.as_ref().map(|link| link.access_point) {
            self.waiting.clear();
            let number = self.next_number();
            let mut bytes = management(DEAUTHENTICATION, access_point, self.own, number);
            bytes.extend(reason.to_le_bytes());
            self.waiting.push_back(bytes);
        }
        self.link = None;
        self.state = state;
    }

    fn forget(&mut self, state: State) {
        self.waiting.clear();
        self.link = None;
        self.state = state;
    }

    fn next_number(&mut self) -> u16 {
        self.number = (self.number + 1) & 0xfff;
        self.number
    }
}

impl Link {
    fn install(&mut self, group: GroupKey) {
        let is_in_use = self.groups[group.index]
            .as_ref()
            .is_some_and(|current| current.has_key(&group.key));
        if !is_in_use {
            self.groups[group.index] = Some(Receiver::new(group.key, group.last_number));
        }
    }
}
