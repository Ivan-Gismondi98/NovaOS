//! Collegamento a una rete e passaggio dei dati.

use core::time::Duration;
use std::collections::VecDeque;

use zeroize::Zeroizing;

use crate::cipher::{Receiver, Sender, Verifier, key_index};
use crate::elements::{
    Agreement, BASIC_RATES, EXTENDED_RATES, Elements, MORE_RATES, RATES, SSID, Ssid, push, request,
};
use crate::frame::{
    Address, DATA, FROM_NETWORK, Frame, HAS_PRIORITY, KEY_MESSAGES, MANAGEMENT, MAX_ETHERNET,
    TO_NETWORK, decapsulate, encapsulate, ethernet, header, management,
};
use crate::handshake::{GroupKey, Handshake, Step};
use crate::high_rates::{self, HighRates};
use crate::keys::{Credentials, expand_sha256};
use crate::reorder::{Arrived, LARGEST_WINDOW, Reorder};
use crate::sae::{COMMITMENT, CONFIRMATION, Exchange, GROUP, Password};
use crate::scan::{Network, Reception};

const JOIN_REQUEST: u16 = 0;
const JOIN_RESPONSE: u16 = 1;
const DISASSOCIATION: u16 = 10;
const AUTHENTICATION: u16 = 11;
const DEAUTHENTICATION: u16 = 12;
const ACTION: u16 = 13;

/// Metodi per presentarsi: aperto, e lo scambio di WPA3.
const OPEN: u16 = 0;
const SAE: u16 = 3;
/// Esiti che non sono un rifiuto: la rete vuole indietro un gettone, o usa il modo diretto.
const NEEDS_TOKEN: u16 = 76;
const IS_DIRECT: u16 = 126;
/// La password non è quella della rete: l'esito della norma, e quello generico che usa `hostapd`.
const NOT_CONFIRMED: [u16; 2] = [15, 1];
/// La rete crede che questo computer sia già collegato, e prima lo verifica.
const TRY_LATER: u16 = 30;
const LONGEST_WAIT: Duration = Duration::from_secs(3);
/// Elemento con un'attesa, e il tipo di quella.
const TIMEOUT: u8 = 56;
const COMEBACK: u8 = 3;
/// Elemento con un gettone.
const EXTENSION: u8 = 255;
const TOKEN: u8 = 93;
const MAX_TOKEN: usize = 254;

/// Domanda per sapere se l'altra parte è ancora collegata, e risposta.
const QUERY: u8 = 8;
const ASKS: u8 = 0;
const ANSWERS: u8 = 1;
/// Accordo per ricevere messaggi a gruppi: la rete lo chiede, il computer risponde, la rete lo chiude.
const GROUPS: u8 = 3;
const PROPOSES: u8 = 0;
const REPLIES: u8 = 1;
const ENDS: u8 = 2;
/// Nell'accordo: il gruppo si conferma subito. Un altro bit permetterebbe più pacchetti in un messaggio, e resta spento.
const IS_IMMEDIATE: u16 = 0x0002;
/// Chiude l'accordo chi trasmette.
const BY_SENDER: u16 = 0x0800;
const DECLINED: u16 = 37;
/// Priorità per cui si accettano gruppi. Le altre servono solo a chi riserva la banda in anticipo.
const PRIORITIES: usize = 8;
const QUERY_INTERVAL: Duration = Duration::from_millis(200);
const QUERY_TIME: Duration = Duration::from_secs(1);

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
/// Lo scambio di WPA3 è lento per il processore di un router.
const EXCHANGE_TIME: Duration = Duration::from_secs(1);
const ATTEMPTS: u32 = 4;
/// `hostapd` ripete ogni messaggio delle chiavi per circa quattro secondi.
const KEYS_TIME: Duration = Duration::from_secs(5);
/// Gli annunci arrivano dieci volte al secondo.
const SILENCE: Duration = Duration::from_secs(10);
/// Dati di un messaggio che contiene un pacchetto solo, anche cifrati.
const MAX_BODY: usize = MAX_ETHERNET + 32;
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
    /// Ciò che la scheda sa usare di 802.11n, se lo sa usare.
    high_rates: Option<HighRates>,
    state: State,
    link: Option<Link>,
    waiting: VecDeque<Vec<u8>>,
    /// Pacchetti Ethernet pronti per chi usa la rete.
    packets: VecDeque<Vec<u8>>,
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
    /// Scambio di WPA3, finché la rete non accetta il computer.
    exchange: Option<Exchange>,
    is_direct: bool,
    /// Da restituire alla rete, che così limita le richieste false.
    token: Vec<u8>,
    handshake: Option<Handshake>,
    /// Si è risposto al primo messaggio delle chiavi: da qui un rifiuto indica la password.
    has_answered: bool,
    sender: Option<Sender>,
    receiver: Option<Receiver>,
    groups: [Option<Receiver>; 4],
    /// Per i messaggi di controllo a più destinatari: la chiave attuale e la precedente.
    verifiers: [Option<Verifier>; 2],
    query: Option<Query>,
    /// Velocità chieste alla rete, se le annuncia.
    high_rates: Option<HighRates>,
    /// La rete le ha accettate: ogni messaggio di dati ha una priorità.
    has_high_rates: bool,
    /// Gruppi concordati, per priorità.
    aggregates: [Option<Reorder>; PRIORITIES],
}

/// Domanda in corso: qualcuno, che può non essere la rete, ha detto che il collegamento è chiuso.
struct Query {
    reason: u16,
    number: [u8; 2],
    next: Duration,
    end: Duration,
}

impl Station {
    /// `own` è l'indirizzo della scheda; `high_rates` ciò che sa usare di 802.11n. Senza, si usano le velocità di base.
    #[must_use]
    pub fn new(own: Address, high_rates: Option<HighRates>) -> Self {
        Self {
            own,
            high_rates,
            state: State::Idle,
            link: None,
            waiting: VecDeque::new(),
            packets: VecDeque::new(),
            number: 0,
        }
    }

    /// Indirizzo della scheda.
    #[must_use]
    pub fn own(&self) -> Address {
        self.own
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
    /// prima: con numeri prevedibili la cifratura non protegge. Se la rete ammette WPA3 si usa quello.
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
        let offer = network.offer;
        let mut exchange = None;
        let handshake = match (credentials, network.security) {
            (Credentials::None, crate::Security::Open) => None,
            (
                Credentials::Passphrase(passphrase),
                crate::Security::Wpa2 | crate::Security::Wpa3,
            ) => {
                // Un numero passa in chiaro: gli altri non devono dipendere da quello.
                let mut numbers = Zeroizing::new([0; 32 + 96]);
                expand_sha256(&random, b"NOVA OS Wi-Fi", &[], &mut *numbers);
                let password = passphrase.password.as_ref().filter(|_| offer.has_wpa3);
                let agreement = if let Some(password) = password {
                    let addresses = [self.own, network.access_point];
                    let password = if offer.is_direct {
                        Password::Direct(&password.secret)
                    } else {
                        Password::Hunted(&password.text)
                    };
                    let mut secret = Zeroizing::new([0; 96]);
                    secret.copy_from_slice(&numbers[32..]);
                    exchange = Exchange::new(&password, addresses, &secret);
                    exchange.as_ref().map(|_| Agreement::Sae)
                } else {
                    offer.wpa2
                };
                let agreement = agreement.ok_or(Refused::Security)?;
                let mut nonce = [0; 32];
                nonce.copy_from_slice(&numbers[..32]);
                Some(Handshake {
                    agreement,
                    master: passphrase.master.clone(),
                    protects: offer.protects,
                    own: self.own,
                    access_point: network.access_point,
                    request: request(
                        agreement,
                        offer.protects,
                        exchange.is_some() && offer.is_direct,
                    ),
                    announced: network.rsn.clone(),
                    extension: network.extension.clone(),
                    nonce,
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
            is_direct: exchange.is_some() && offer.is_direct,
            exchange,
            token: Vec::new(),
            handshake,
            has_answered: false,
            sender: None,
            receiver: None,
            groups: [const { None }; 4],
            verifiers: [None, None],
            query: None,
            high_rates: self.high_rates.filter(|_| network.has_high_rates),
            has_high_rates: false,
            aggregates: [const { None }; PRIORITIES],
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
                let is_exchange = link.exchange.is_some();
                link.deadline = now
                    + if is_exchange {
                        EXCHANGE_TIME
                    } else {
                        ANSWER_TIME
                    };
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
            State::Connected => {
                self.expire(now);
                self.ask(now);
            }
            _ => {}
        }
    }

    /// Se la rete non risponde alla domanda, il collegamento è davvero chiuso.
    fn ask(&mut self, now: Duration) {
        let Some(query) = self.link.as_mut().and_then(|link| link.query.as_mut()) else {
            return;
        };
        if now >= query.end {
            let reason = query.reason;
            self.close(LEAVING, State::Failed(Failure::Closed(reason)));
        } else if now >= query.next {
            query.next = now + QUERY_INTERVAL;
            let [first, second] = query.number;
            self.send_control(ACTION, &[QUERY, ASKS, first, second]);
        }
    }

    /// Un messaggio ricevuto dalla radio. Restituisce il primo pacchetto Ethernet pronto, tra quelli che erano per questo
    /// computer e che la rete ha protetto come concordato. Un messaggio può sbloccarne altri arrivati prima: si leggono
    /// con [`Self::packet`].
    pub fn receive(&mut self, bytes: &[u8], now: Duration) -> Option<Vec<u8>> {
        if let (Some(frame), Some(link)) = (Frame::parse(bytes), &self.link) {
            let is_for_us = frame.receiver == self.own || frame.receiver.is_group();
            if frame.transmitter == link.access_point && is_for_us {
                match frame.kind() {
                    MANAGEMENT => self.control(&frame, now),
                    DATA => self.data(&frame, now),
                    _ => {}
                }
            }
        }
        self.packet()
    }

    /// Prossimo pacchetto Ethernet arrivato. Va chiamata finché ne restituisce, dopo [`Self::receive`] e
    /// [`Self::tick`].
    pub fn packet(&mut self) -> Option<Vec<u8>> {
        self.packets.pop_front()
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
        let addresses = [link.access_point, self.own, to];
        let mut bytes = if link.has_high_rates {
            // La priorità è sempre quella normale, zero.
            let control = DATA << 2 | TO_NETWORK | HAS_PRIORITY;
            [&header(control, addresses, number)[..], &[0, 0]].concat()
        } else {
            header(DATA << 2 | TO_NETWORK, addresses, number)
        };
        let body = encapsulate(kind, payload);
        if encrypts && link.handshake.is_some() {
            bytes = link.sender.as_mut()?.seal(bytes, &body)?;
        } else {
            bytes.extend(body);
        }
        self.waiting.push_back(bytes);
        Some(())
    }

    /// Vero se i messaggi che chiudono il collegamento devono essere autentici.
    fn is_protected(&self) -> bool {
        self.link.as_ref().is_some_and(|link| {
            let protects = link.handshake.as_ref().is_some_and(|it| it.protects);
            protects && link.sender.is_some()
        })
    }

    /// Un messaggio di controllo diretto al punto di accesso, cifrato se lo si è concordato.
    fn send_control(&mut self, subtype: u16, body: &[u8]) {
        if self.waiting.len() >= MAX_WAITING {
            return;
        }
        let number = self.next_number();
        let is_protected = self.is_protected();
        let Some(link) = &mut self.link else {
            return;
        };
        let mut bytes = management(subtype, link.access_point, self.own, number);
        if is_protected {
            let sealed = link.sender.as_mut().and_then(|it| it.seal(bytes, body));
            self.waiting.extend(sealed);
        } else {
            bytes.extend(body);
            self.waiting.push_back(bytes);
        }
    }

    /// Un messaggio di controllo. Quelli che cambiano il collegamento contano solo se vengono dalla rete, quando si è
    /// concordato di proteggerli.
    fn control(&mut self, frame: &Frame<'_>, now: Duration) {
        let must_be_authentic =
            matches!(frame.subtype(), DEAUTHENTICATION | DISASSOCIATION | ACTION);
        if !must_be_authentic || !self.is_protected() {
            if !frame.is_protected() {
                self.manage(frame, now);
            }
            return;
        }
        let Some(link) = &mut self.link else {
            return;
        };
        if frame.receiver.is_group() {
            let mut verifiers = link.verifiers.iter_mut().flatten();
            if let Some(body) = verifiers.find_map(|verifier| verifier.verify(frame)) {
                self.manage(&Frame { body, ..*frame }, now);
            }
        } else if frame.is_protected() {
            let receiver = link
                .receiver
                .as_mut()
                .filter(|_| key_index(frame.body) == Some(0));
            if let Some(body) = receiver.and_then(|receiver| receiver.open(frame)) {
                link.last_heard = now;
                self.manage(
                    &Frame {
                        body: &body,
                        ..*frame
                    },
                    now,
                );
            }
        } else if frame.subtype() != ACTION
            && link.query.is_none()
            && let Some(reason) = frame.body.first_chunk()
        {
            // Di un estraneo, oppure di una rete ripartita, che non ha più le chiavi: lo si chiede.
            link.query = Some(Query {
                reason: u16::from_le_bytes(*reason),
                number: self.number.to_le_bytes(),
                next: now,
                end: now + QUERY_TIME,
            });
            self.ask(now);
        }
    }

    /// Una risposta allo scambio di WPA3.
    fn exchange(&mut self, step: u16, status: u16, body: &[u8], now: Duration) {
        let Some(link) = &mut self.link else {
            return;
        };
        let Some(exchange) = &mut link.exchange else {
            return;
        };
        let wanted = if link.is_direct { IS_DIRECT } else { 0 };
        match (step, exchange.has_agreed()) {
            (1, false) if status == NEEDS_TOKEN => {
                let Some(rest) = body.strip_prefix(&GROUP) else {
                    return;
                };
                let token = if link.is_direct {
                    Elements(rest)
                        .find(EXTENSION)
                        .and_then(|it| it.strip_prefix(&[TOKEN]))
                } else {
                    Some(rest)
                };
                let Some(token) = token.filter(|it| (1..=MAX_TOKEN).contains(&it.len())) else {
                    return;
                };
                link.token = token.to_vec();
                link.deadline = now;
            }
            (1, false) if status == wanted => {
                let commitment = body.strip_prefix(&GROUP);
                let commitment = commitment.and_then(<[u8]>::first_chunk::<COMMITMENT>);
                if !commitment.is_some_and(|commitment| exchange.agree(commitment)) {
                    return;
                }
                link.attempts = 0;
                link.deadline = now;
            }
            (2, true) if status == 0 => {
                let Some(confirmation) = body.first_chunk::<CONFIRMATION>() else {
                    return;
                };
                let (Some(master), Some(handshake)) =
                    (exchange.verify(confirmation), &mut link.handshake)
                else {
                    return self.close(LEAVING, State::Failed(Failure::WrongPassphrase));
                };
                handshake.master = master;
                link.exchange = None;
                link.is_accepted = true;
                link.attempts = 0;
                link.deadline = now;
            }
            (2, true) if NOT_CONFIRMED.contains(&status) => {
                return self.close(LEAVING, State::Failed(Failure::WrongPassphrase));
            }
            (1, false) | (2, true) if status != 0 && status != IS_DIRECT => {
                return self.close(LEAVING, State::Failed(Failure::Rejected(status)));
            }
            _ => return,
        }
        self.tick(now);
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
                let (Some(method), Some(step), Some(status)) = (word(0), word(2), word(4)) else {
                    return;
                };
                if link.exchange.is_some() {
                    if method == SAE {
                        self.exchange(step, status, &frame.body[6..], now);
                    }
                    return;
                }
                // Metodo aperto: la password si verifica dopo, con le chiavi.
                if (method, step) != (OPEN, 2) {
                    return;
                }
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
                let elements = Elements(&frame.body[6..]);
                if status == TRY_LATER
                    && let Some(&[COMEBACK, a, b, c, d]) = elements.find(TIMEOUT)
                {
                    let units = u64::from(u32::from_le_bytes([a, b, c, d]));
                    link.deadline = now + LONGEST_WAIT.min(Duration::from_micros(units * 1024));
                    return;
                }
                if status != 0 {
                    return self.close(LEAVING, State::Failed(Failure::Rejected(status)));
                }
                link.has_high_rates =
                    link.high_rates.is_some() && high_rates::are_offered(&frame.body[6..]);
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
            (ACTION, State::Connected) if frame.body.first() == Some(&GROUPS) => {
                if !frame.receiver.is_group() {
                    self.negotiate(&frame.body[1..], now);
                }
            }
            (ACTION, State::Connected) => {
                let Some(&[QUERY, kind, first, second]) = frame.body.first_chunk() else {
                    return;
                };
                let number = [first, second];
                if kind == ASKS {
                    self.send_control(ACTION, &[QUERY, ANSWERS, first, second]);
                } else if kind == ANSWERS
                    && link.query.as_ref().is_some_and(|it| it.number == number)
                {
                    link.query = None;
                }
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

    /// L'accordo per ricevere messaggi a gruppi, con una priorità. Lo propone e lo chiude solo la rete.
    fn negotiate(&mut self, body: &[u8], now: Duration) {
        let Some(link) = &mut self.link else {
            return;
        };
        let mut ready = Vec::new();
        match *body {
            [PROPOSES, token, p0, p1, _, _, s0, s1, ..] if self.waiting.len() < MAX_WAITING => {
                let wanted = u16::from_le_bytes([p0, p1]);
                let priority = usize::from(wanted >> 2 & 0xf);
                let size = match wanted >> 6 {
                    0 => LARGEST_WINDOW,
                    size => size.min(LARGEST_WINDOW),
                };
                // Una scheda che non ha chiesto le velocità alte non conferma i gruppi.
                let place = link.aggregates.get_mut(priority);
                let place = place.filter(|_| link.has_high_rates && wanted & IS_IMMEDIATE != 0);
                let status = if place.is_some() { 0 } else { DECLINED };
                if let Some(place) = place
                    // Una domanda ripetuta non cambia un accordo già in uso.
                    && place.as_ref().is_none_or(|current| current.token != token)
                {
                    if let Some(current) = place {
                        current.finish(&mut ready);
                    }
                    let first = u16::from_le_bytes([s0, s1]) >> 4;
                    *place = Some(Reorder::new(token, first, size));
                }
                let accepted = wanted & 0x3c | IS_IMMEDIATE | size << 6;
                let ([s0, s1], [p0, p1]) = (status.to_le_bytes(), accepted.to_le_bytes());
                self.send_control(ACTION, &[GROUPS, REPLIES, token, s0, s1, p0, p1, 0, 0]);
            }
            [ENDS, p0, p1, ..] => {
                let which = u16::from_le_bytes([p0, p1]);
                let place = link.aggregates.get_mut(usize::from(which >> 12));
                let place = place.filter(|_| which & BY_SENDER != 0);
                if let Some(mut current) = place.and_then(Option::take) {
                    current.finish(&mut ready);
                }
            }
            _ => {}
        }
        self.deliver(ready, now);
    }

    /// Smette di attendere i messaggi dei gruppi che la rete non ripete più.
    fn expire(&mut self, now: Duration) {
        let mut ready = Vec::new();
        if let Some(link) = &mut self.link {
            for groups in link.aggregates.iter_mut().flatten() {
                groups.expire(now, &mut ready);
            }
        }
        self.deliver(ready, now);
    }

    fn data(&mut self, frame: &Frame<'_>, now: Duration) {
        let Some(link) = &mut self.link else {
            return;
        };
        // I tipi oltre il primo non hanno contenuto; con la priorità si aggiunge il bit 8.
        let is_plain_data = frame.subtype() & 7 == 0;
        let is_ours = frame.third == self.own;
        if !matches!(self.state, State::Securing | State::Connected)
            || !is_plain_data
            || frame.control & (TO_NETWORK | FROM_NETWORK) != FROM_NETWORK
            || frame.is_aggregate()
            || frame.body.len() > MAX_BODY
            || is_ours
        {
            return;
        }
        let is_group = frame.receiver.is_group();
        let was_encrypted = frame.is_protected();
        let opened = if !was_encrypted {
            Some((None, frame.body.to_vec()))
        } else {
            // A ciascuna chiave solo i propri messaggi: chi conosce quella di gruppo non può
            // scrivere a un solo computer.
            match key_index(frame.body) {
                Some(index) if is_group => link.groups[index]
                    .as_mut()
                    .and_then(|receiver| receiver.open(frame))
                    .map(|body| (None, body)),
                Some(0) => link
                    .receiver
                    .as_ref()
                    .and_then(|receiver| receiver.read(frame))
                    .map(|(number, body)| (Some(number), body)),
                _ => None,
            }
        };
        let Some((number, body)) = opened else {
            return;
        };
        if was_encrypted {
            link.last_heard = now;
        }
        // In una rete protetta un messaggio in chiaro può essere di chiunque: non deve occupare il posto di un altro.
        let is_in_line = was_encrypted || link.handshake.is_none();
        let arrived = Arrived {
            number,
            priority: frame.priority(),
            receiver: frame.receiver,
            source: frame.third,
            was_encrypted,
            body,
        };
        let mut ready = Vec::new();
        let groups = link.aggregates.get_mut(arrived.priority);
        match groups.and_then(Option::as_mut) {
            Some(groups) if is_in_line && !is_group && frame.quality.is_some() => {
                groups.insert(frame.sequence >> 4, arrived, now, &mut ready);
            }
            _ => ready.push(arrived),
        }
        self.deliver(ready, now);
    }

    /// Usa i messaggi, nell'ordine in cui la rete li ha inviati.
    fn deliver(&mut self, ready: Vec<Arrived>, now: Duration) {
        for arrived in ready {
            // Un messaggio delle chiavi può aver chiuso il collegamento.
            let Some(link) = &mut self.link else {
                return;
            };
            if let Some(number) = arrived.number {
                let mut receiver = link.receiver.as_mut();
                let is_new = |it: &mut &mut Receiver| it.accept(arrived.priority, number);
                if !receiver.as_mut().is_some_and(is_new) {
                    continue;
                }
            }
            self.use_message(&arrived, now);
        }
    }

    fn use_message(&mut self, arrived: &Arrived, now: Duration) {
        let (Some(link), Some((kind, payload))) = (&mut self.link, decapsulate(&arrived.body))
        else {
            return;
        };
        if kind == KEY_MESSAGES {
            let is_for_one = !arrived.receiver.is_group();
            if is_for_one && arrived.source == link.access_point {
                self.agree(payload, arrived.was_encrypted, now);
            }
            return;
        }
        let is_allowed = arrived.was_encrypted || link.handshake.is_none();
        if self.state != State::Connected || !is_allowed {
            return;
        }
        link.last_heard = now;
        let packet = ethernet(arrived.receiver, arrived.source, kind, payload);
        self.packets.extend(packet);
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
        let link = self.link.as_mut()?;
        let mut bytes = management(AUTHENTICATION, link.access_point, self.own, number);
        if let Some(exchange) = &mut link.exchange {
            let confirmation = exchange.has_agreed().then(|| exchange.confirm());
            let step = if confirmation.is_some() { 2 } else { 1 };
            let status = if link.is_direct && step == 1 {
                IS_DIRECT
            } else {
                0
            };
            for word in [SAE, step, status] {
                bytes.extend(word.to_le_bytes());
            }
            if let Some(confirmation) = confirmation {
                bytes.extend(confirmation?);
                return Some(bytes);
            }
            bytes.extend(GROUP);
            if !link.is_direct {
                bytes.extend(&link.token);
            }
            bytes.extend(exchange.commitment());
            if link.is_direct && !link.token.is_empty() {
                push(&mut bytes, EXTENSION, &[&[TOKEN], &link.token[..]].concat());
            }
            return Some(bytes);
        }
        // Metodo aperto, primo messaggio, nessun errore.
        for word in [OPEN, 1, 0] {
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
        if let Some(high_rates) = link.high_rates {
            high_rates.ask(&mut bytes);
        }
        if let Some(handshake) = &link.handshake {
            bytes.extend(&handshake.request);
        }
        Some(bytes)
    }

    fn close(&mut self, reason: u16, state: State) {
        if self.link.is_some() {
            self.waiting.clear();
            self.send_control(DEAUTHENTICATION, &reason.to_le_bytes());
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
        if let Some((id, last, key)) = group.control {
            let is_in_use = |it: &Option<Verifier>| it.as_ref().is_some_and(|it| it.has_key(&key));
            if !self.verifiers.iter().any(is_in_use) {
                self.verifiers.rotate_right(1);
                self.verifiers[0] = Some(Verifier::new(id, last, key));
            }
        }
    }
}
