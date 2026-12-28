//! Un collegamento con il server: scambio delle chiavi, pacchetti e tempi.

use core::fmt;
use core::net::{IpAddr, SocketAddr};
use core::time::Duration;
use std::sync::Arc;

use gotatun_noise::index_table::IndexTable;
use gotatun_noise::rate_limiter::RateLimiter;
use gotatun_noise::{Tunn, TunnResult};
use gotatun_packet::WgKind;

use crate::{Configuration, Networks};

/// Byte di un messaggio o di un pacchetto.
pub type Packet = gotatun_packet::Packet<[u8]>;

/// Dimensione usuale: con le intestazioni di `WireGuard` entra in una rete da 1500 byte.
const DEFAULT_MTU: u16 = 1420;
/// Richieste al secondo accettate da ogni indirizzo prima di chiedere una prova.
const HANDSHAKES_PER_SECOND: u64 = 20;

/// Collegamento con il server. Alla creazione non produce messaggi: li produce da
/// [`Self::connect`] in poi, e smette quando viene eliminato.
pub struct Tunnel {
    inner: Tunn,
    limiter: Arc<RateLimiter>,
    allowed: Networks,
    mtu: u16,
    connected: bool,
    /// Il server non ha ancora risposto all'ultima richiesta.
    waiting: bool,
}

/// Il processore non offre numeri casuali: senza, le chiavi sarebbero prevedibili.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRandomness;

/// Perché un pacchetto non può passare dalla VPN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Prima di [`Tunnel::connect`].
    NotConnected,
    /// Più grande di quanto ammesso.
    TooLong,
    /// Non è un pacchetto IP intero.
    Malformed,
    /// La destinazione non è tra le reti del server.
    NotAllowed,
}

/// Che cosa fare dopo un messaggio della rete.
#[derive(Default)]
pub struct Received {
    /// Messaggi per il server.
    pub send: Vec<Packet>,
    /// Pacchetto arrivato dalla VPN, già verificato.
    pub packet: Option<Packet>,
}

/// Che cosa fare con il passare del tempo.
pub enum Tick {
    Nothing,
    /// Messaggio per il server.
    Send(Packet),
    /// Il server non risponde da un minuto e mezzo e i tentativi sono finiti. I pacchetti in
    /// attesa sono stati eliminati. Per riprovare: [`Tunnel::connect`].
    Unreachable,
}

/// Stato da mostrare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// Da quanto sono in uso le chiavi attuali. Manca se non c'è un collegamento.
    pub last_handshake: Option<Duration>,
    pub sent: usize,
    pub received: usize,
    pub waiting: bool,
}

impl Tunnel {
    /// Prepara il collegamento, senza produrre messaggi.
    ///
    /// # Errors
    ///
    /// Se il processore non offre numeri casuali.
    pub fn new(configuration: &Configuration) -> Result<Self, NoRandomness> {
        getrandom::fill(&mut [0; 32]).map_err(|_| NoRandomness)?;
        let peer = &configuration.peer;
        let public = configuration.private_key.public();
        let limiter = Arc::new(RateLimiter::new(&public.0, HANDSHAKES_PER_SECOND));
        Ok(Self {
            inner: Tunn::new(
                configuration.private_key.0.clone(),
                peer.public_key.0,
                peer.preshared_key.as_ref().map(|key| key.0.clone()),
                peer.keepalive,
                IndexTable::from_os_rng(),
                limiter.clone(),
            ),
            limiter,
            allowed: peer.allowed.clone(),
            mtu: configuration.mtu.unwrap_or(DEFAULT_MTU),
            connected: false,
            waiting: false,
        })
    }

    /// Dimensione massima dei pacchetti da inviare.
    #[must_use]
    pub const fn mtu(&self) -> u16 {
        self.mtu
    }

    /// L'ora che accompagna la prossima richiesta, dal 1970. Va conservata per [`Self::advance_time`].
    #[must_use]
    pub fn time(&self) -> Duration {
        self.inner.time()
    }

    /// Fa in modo che l'ora delle richieste non preceda `time`. Il server rifiuta una richiesta meno recente
    /// dell'ultima: senza, basterebbe un orologio riportato indietro per non potersi più collegare.
    pub fn advance_time(&mut self, time: Duration) {
        self.inner.advance_time(time);
    }

    /// Inizia, o ricomincia da capo, il collegamento. Restituisce la richiesta per il server.
    pub fn connect(&mut self) -> Option<Packet> {
        self.inner.reset();
        self.connected = true;
        let request = self.inner.format_handshake_initiation(true)?;
        Some(self.outgoing(request.into()))
    }

    /// Cifra un pacchetto IP. Senza risultato, il pacchetto attende la risposta del server.
    ///
    /// # Errors
    ///
    /// Se il pacchetto non può passare dalla VPN.
    pub fn send(&mut self, packet: Packet) -> Result<Option<Packet>, Refused> {
        if !self.connected {
            return Err(Refused::NotConnected);
        }
        if packet.len() > self.mtu.into() {
            return Err(Refused::TooLong);
        }
        let (_, destination) = addresses(&packet).ok_or(Refused::Malformed)?;
        if !self.allowed.contain(destination) {
            return Err(Refused::NotAllowed);
        }
        let mtu = self.mtu;
        let message = self.inner.handle_outgoing_packet(packet, || mtu);
        Ok(message.map(|message| self.outgoing(message)))
    }

    /// Esamina un messaggio della rete. Quelli falsi, ripetuti o alterati non hanno effetto.
    pub fn receive(&mut self, source: SocketAddr, message: Packet) -> Received {
        let mut received = Received::default();
        if !self.connected {
            return received;
        }
        let result = match self.limiter.verify_packet(source, message) {
            Ok(message) => self.inner.handle_incoming_packet(message),
            Err(result) => result,
        };
        match result {
            TunnResult::Done | TunnResult::Err(_) => {}
            TunnResult::WriteToNetwork(message) => {
                // Il primo messaggio cifrato conferma al server lo scambio riuscito.
                let ready = matches!(message, WgKind::Data(_));
                received.send.push(self.outgoing(message));
                if ready {
                    self.ready(&mut received);
                }
            }
            TunnResult::WriteToTunnel(packet) => {
                self.ready(&mut received);
                received.packet = self.incoming(packet);
            }
        }
        received
    }

    /// Da chiamare circa ogni quarto di secondo: rinnova le chiavi e ripete le richieste.
    pub fn tick(&mut self) -> Tick {
        if !self.connected {
            return Tick::Nothing;
        }
        match self.inner.update_timers() {
            Ok(None) => Tick::Nothing,
            Ok(Some(message)) => Tick::Send(self.outgoing(message)),
            // Le chiavi scadono anche senza traffico: in quel caso basta il prossimo pacchetto.
            Err(_) if !self.waiting => Tick::Nothing,
            Err(_) => {
                self.waiting = false;
                Tick::Unreachable
            }
        }
    }

    #[must_use]
    pub fn status(&self) -> Status {
        let (last_handshake, sent, received, ..) = self.inner.stats();
        Status {
            last_handshake,
            sent,
            received,
            waiting: self.waiting,
        }
    }

    fn outgoing(&mut self, message: WgKind) -> Packet {
        self.waiting |= matches!(message, WgKind::HandshakeInit(_));
        message.into()
    }

    /// Le chiavi sono valide: partono i pacchetti in attesa.
    fn ready(&mut self, received: &mut Received) {
        self.waiting = false;
        let mtu = self.mtu;
        let queued = self.inner.get_queued_packets(|| mtu).map(Packet::from);
        received.send.extend(queued);
    }

    /// Toglie il riempimento e controlla che il server possa usare quel mittente. Un pacchetto
    /// vuoto serve solo a mantenere il collegamento.
    fn incoming(&self, mut packet: Packet) -> Option<Packet> {
        let length = length(&packet)?;
        packet.truncate(length);
        let (source, _) = addresses(&packet)?;
        self.allowed.contain(source).then_some(packet)
    }
}

impl fmt::Debug for Tunnel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Tunnel")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

/// Lunghezza dichiarata nell'intestazione, se il pacchetto la contiene per intero.
fn length(packet: &[u8]) -> Option<usize> {
    let field = |at: usize| {
        let bytes = packet.get(at..at + 2)?;
        Some(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
    };
    let (length, header) = match packet.first()? >> 4 {
        4 => (field(2)?, usize::from(packet[0] & 0xf) * 4),
        6 => (40 + field(4)?, 40),
        _ => return None,
    };
    (header >= 20 && (header..=packet.len()).contains(&length)).then_some(length)
}

/// Mittente e destinatario di un pacchetto IP intero, senza byte in più.
fn addresses(packet: &[u8]) -> Option<(IpAddr, IpAddr)> {
    if length(packet)? != packet.len() {
        return None;
    }
    if packet[0] >> 4 == 4 {
        let (source, destination) = packet.get(12..20)?.split_at(4);
        let address = |bytes: &[u8]| Some(IpAddr::from(<[u8; 4]>::try_from(bytes).ok()?));
        Some((address(source)?, address(destination)?))
    } else {
        let (source, destination) = packet.get(8..40)?.split_at(16);
        let address = |bytes: &[u8]| Some(IpAddr::from(<[u8; 16]>::try_from(bytes).ok()?));
        Some((address(source)?, address(destination)?))
    }
}
