//! La scheda in funzione.

use core::time::Duration;

use nova_registers::Registers;

use crate::bus::{Access, Bus};
use crate::firmware::{self, Firmware};
use crate::frame::{self, Description, Rate, Selection};
use crate::mac::{self, Role};
use crate::power;
use crate::program::Commands;
use crate::queues::{Queue, Queues};
use crate::radio::{self, FIRST_HIGH, Radio};
use crate::settings::Settings;
use crate::{CHANNELS, Failure, antenna, needs_announcement};

/// Spazio per ciò che la scheda consegna: informazioni, misure, messaggio e somma di controllo.
pub const MAX_RECEIVED: usize = 24 + 120 + 3 + crate::MAX_FRAME + 4;

/// Ogni quanto si adatta la sensibilità.
const ADAPTATION: Duration = Duration::from_secs(2);
/// Per quanto vale un annuncio sentito su un canale dei radar.
const ANNOUNCEMENT: Duration = Duration::from_secs(30);
/// Segnale da cui si parte prima di aver sentito il punto di accesso.
const UNKNOWN: i16 = -80;

/// Registri degli interrupt: quelli attivi e quelli avvenuti, di cui si azzera un bit scrivendolo.
const ENABLED: [u16; 3] = [0xb0, 0xb8, 0x10b8];
const CAUSES: [u16; 3] = [0xb4, 0xbc, 0x10bc];
/// Messaggio ricevuto, posti finiti, dati trasmessi, gestione trasmessa.
const USED: u32 = 1 << 0 | 1 << 1 | 1 << 4 | 1 << 6;

/// Messaggio radio e forza del segnale in dBm.
pub type Received<'a> = (&'a [u8], i8);

/// Che cosa è accaduto dall'ultima lettura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interrupts {
    None,
    Some,
    /// La scheda non risponde più, per esempio perché è stata tolta.
    Lost,
}

/// Punto di accesso con cui si sta parlando.
#[derive(Clone, Copy, Debug)]
struct Peer {
    address: [u8; 6],
    is_joined: bool,
    /// Somma mobile di otto misure in dBm. `None` prima della prima.
    signals: Option<i16>,
}

impl Peer {
    fn signal(&self) -> i8 {
        self.signals
            .map_or(UNKNOWN, |signals| signals.div_euclid(8)) as i8
    }

    /// Media, perché un solo messaggio dice poco.
    fn hear(&mut self, signal: i8) {
        let signal = i16::from(signal);
        self.signals = Some(match self.signals {
            Some(signals) => signals - signals.div_euclid(8) + signal,
            None => signal * 8,
        });
    }
}

/// Una scheda accesa, in ascolto su un canale.
#[derive(Debug)]
pub struct Card<B> {
    pub(crate) bus: B,
    queues: Queues,
    commands: Commands,
    settings: Settings,
    radio: Radio,
    channel: u8,
    /// Canale dell'ultima calibrazione.
    calibrated: Option<u8>,
    peer: Option<Peer>,
    /// Ultimo annuncio sentito su ogni canale.
    announced: [Option<Duration>; CHANNELS.len()],
    adapted: Duration,
}

/// Impedisce a una scheda di usare la memoria indicata da un driver precedente. Non serve che sia accesa.
pub fn silence(bus: &mut impl Bus) {
    bus.write8(power::CONTROL, 0);
}

impl<B: Bus> Card<B> {
    /// Accende la scheda, consegna il programma e si mette in ascolto sul primo canale. `memory` è di almeno
    /// [`crate::MEMORY`] byte, e la scheda la vede all'indirizzo `address`. Dura circa mezzo secondo.
    pub fn start(
        mut bus: B,
        memory: Registers,
        address: u64,
        firmware: &Firmware<'_>,
        now: Duration,
    ) -> Result<Self, Failure> {
        let Some(mut queues) = Queues::new(memory, address) else {
            return Err(Failure("la scheda non raggiunge la memoria"));
        };
        let version = bus.read32(0xf0);
        if version == u32::MAX {
            return Err(Failure("la scheda non risponde"));
        }
        let cut = (version >> 12 & 0xf) as u8;
        // Impostazione del collegamento con il computer, consigliata dal costruttore.
        write_link(&mut bus, 0x09, 0x6380);

        queues.reset(&mut bus);
        power::turn_on(&mut bus)?;
        let settings = Settings::read(&mut bus)?;
        firmware::load(&mut bus, &mut queues, firmware)?;
        let mut commands = Commands::default();
        // Il programma può riavviare la parte Bluetooth, se si blocca.
        commands.short(&mut bus, [0xd1, 1, 0, 0, 0, 0, 0, 0])?;
        mac::prepare(&mut bus)?;
        let radio = radio::prepare(&mut bus, &settings, cut);
        commands.introduce(&mut bus, &mut queues, &settings, cut)?;
        antenna::prepare(&mut bus, &mut commands, &settings)?;
        mac::listen(&mut bus, settings.address);

        let mut card = Self {
            bus,
            queues,
            commands,
            settings,
            radio,
            channel: CHANNELS[0],
            calibrated: None,
            peer: None,
            announced: [None; CHANNELS.len()],
            adapted: now,
        };
        card.retune(CHANNELS[0]);
        for (register, value) in ENABLED.into_iter().zip([USED, 0, 0]) {
            card.bus.write32(register, value);
        }
        Ok(card)
    }

    /// Indirizzo assegnato dal costruttore.
    #[must_use]
    pub fn address(&self) -> [u8; 6] {
        self.settings.address
    }

    /// Risponde a un altro indirizzo, finché non riparte. Quello del costruttore non cambia.
    pub fn set_address(&mut self, address: [u8; 6]) {
        mac::set_address(&mut self.bus, address);
    }

    /// Variante dei componenti radio, per la diagnosi.
    #[must_use]
    pub fn variant(&self) -> u8 {
        self.settings.variant
    }

    #[must_use]
    pub fn channel(&self) -> u8 {
        self.channel
    }

    /// Ascolta un altro canale. Falso se non è in [`CHANNELS`].
    pub fn tune(&mut self, channel: u8) -> bool {
        let is_known = CHANNELS.contains(&channel);
        if is_known && channel != self.channel {
            self.retune(channel);
        }
        is_known
    }

    fn retune(&mut self, channel: u8) {
        radio::tune(&mut self.bus, &self.radio, &self.settings, channel);
        antenna::select(&mut self.bus, &self.settings, channel);
        radio::set_power(&mut self.bus, &self.settings.power, channel);
        self.channel = channel;
    }

    /// Istante entro cui chiamare [`Self::adapt`].
    #[must_use]
    pub fn deadline(&self) -> Duration {
        self.adapted + ADAPTATION
    }

    /// Adatta la sensibilità, se è ora.
    pub fn adapt(&mut self, now: Duration) {
        if now >= self.deadline() {
            self.adapted = now;
            let signal = self.peer.filter(|peer| peer.is_joined);
            let is_high = self.channel >= FIRST_HIGH;
            self.radio
                .adapt(&mut self.bus, signal.map(|peer| peer.signal()), is_high);
        }
    }

    /// Legge e azzera le cause degli interrupt.
    pub fn acknowledge(&mut self) -> Interrupts {
        let mut result = Interrupts::None;
        for register in CAUSES {
            let causes = self.bus.read32(register);
            if causes == u32::MAX {
                return Interrupts::Lost;
            }
            if causes != 0 {
                self.bus.write32(register, causes);
                result = Interrupts::Some;
            }
        }
        result
    }

    /// Vero se [`Self::send`] può trasmettere qualunque messaggio.
    pub fn has_room(&mut self) -> Result<bool, Failure> {
        Ok(self.queues.has_room(&mut self.bus, Queue::Data)?
            && self.queues.has_room(&mut self.bus, Queue::Management)?)
    }

    /// Trasmette un messaggio radio sul canale attuale. Falso se non lo può fare, e allora va perso.
    pub fn send(&mut self, frame: &[u8], now: Duration) -> Result<bool, Failure> {
        let Some(header) = Header::decode(frame) else {
            return Ok(false);
        };
        if frame.len() > crate::MAX_FRAME || !self.may_transmit(now) {
            return Ok(false);
        }
        if header.is(MANAGEMENT, AUTHENTICATION) {
            self.meet(header.to)?;
        }
        let is_high = self.channel >= FIRST_HIGH;
        let slowest = if is_high { Rate::M6 } else { Rate::M1 };
        let (queue, selection, rate) = if header.kind == DATA {
            let peer = self.peer.filter(|peer| peer.address == header.to);
            let rate = peer.map_or(slowest, |peer| Rate::for_signal(peer.signal()));
            (Queue::Data, Selection::Data, rate)
        } else {
            (Queue::Management, Selection::Management, slowest)
        };
        let description = Description::frame(frame, selection, rate);
        let is_sent = self.queues.send(&mut self.bus, queue, description, frame)?;
        if is_sent && header.is_farewell() {
            self.leave();
        }
        Ok(is_sent)
    }

    fn may_transmit(&self, now: Duration) -> bool {
        let last = CHANNELS
            .iter()
            .position(|channel| *channel == self.channel)
            .and_then(|index| self.announced[index]);
        !needs_announcement(self.channel)
            || last.is_some_and(|last| now.saturating_sub(last) < ANNOUNCEMENT)
    }

    /// Comincia a parlare con un punto di accesso.
    fn meet(&mut self, address: [u8; 6]) -> Result<(), Failure> {
        if self.calibrated != Some(self.channel) {
            self.commands.calibrate(&mut self.bus, &mut self.queues)?;
            radio::finish_calibration(&mut self.bus)?;
            self.calibrated = Some(self.channel);
        }
        if self.peer.is_none_or(|peer| peer.address != address) {
            self.leave();
            mac::set_access_point(&mut self.bus, address);
            self.peer = Some(Peer {
                address,
                is_joined: false,
                signals: None,
            });
        }
        Ok(())
    }

    fn leave(&mut self) {
        if self.peer.take().is_some_and(|peer| peer.is_joined) {
            mac::set_role(&mut self.bus, Role::None);
        }
    }

    /// Prossimo messaggio ricevuto e forza del segnale in dBm. `Some(None)` se la scheda ha consegnato altro, `None` se
    /// non c'è più nulla.
    pub fn receive<'a>(
        &mut self,
        buffer: &'a mut [u8; MAX_RECEIVED],
        now: Duration,
    ) -> Result<Option<Option<Received<'a>>>, Failure> {
        let Some(data) = self.queues.receive(&mut self.bus, buffer)? else {
            return Ok(None);
        };
        let received = frame::decode(data, self.settings.variant)
            .filter(|(frame, _)| frame.len() <= crate::MAX_FRAME);
        if let Some((frame, signal)) = received
            && let Some(header) = Header::decode(frame)
        {
            self.observe(header, frame, signal, now);
        }
        Ok(Some(received))
    }

    /// Ciò che la scheda deve sapere dei messaggi ricevuti.
    fn observe(&mut self, header: Header, frame: &[u8], signal: i8, now: Duration) {
        if (header.is(MANAGEMENT, BEACON) || header.is(MANAGEMENT, PROBE_RESPONSE))
            && let Some(index) = CHANNELS.iter().position(|channel| *channel == self.channel)
        {
            self.announced[index] = Some(now);
        }
        let Some(peer) = self
            .peer
            .as_mut()
            .filter(|peer| peer.address == header.from)
        else {
            return;
        };
        peer.hear(signal);
        if header.is_farewell() {
            self.leave();
        } else if header.is(MANAGEMENT, ASSOCIATION_RESPONSE)
            && let Some(&[_, _, 0, 0, low, high]) = frame.get(24..30)
        {
            peer.is_joined = true;
            mac::set_member(&mut self.bus, u16::from_le_bytes([low, high]));
            mac::set_role(&mut self.bus, Role::Member);
        }
    }

    /// Spegne la scheda, che poi può solo ripartire con [`Self::start`].
    pub fn stop(&mut self) -> Result<(), Failure> {
        for register in ENABLED {
            self.bus.write32(register, 0);
        }
        power::turn_off(&mut self.bus)
    }
}

const MANAGEMENT: u8 = 0;
const DATA: u8 = 2;
const ASSOCIATION_RESPONSE: u8 = 1;
const PROBE_RESPONSE: u8 = 5;
const BEACON: u8 = 8;
const DISASSOCIATION: u8 = 10;
const AUTHENTICATION: u8 = 11;
const DEAUTHENTICATION: u8 = 12;

/// Le parti dell'intestazione che contano qui.
#[derive(Clone, Copy, Debug)]
struct Header {
    kind: u8,
    subtype: u8,
    to: [u8; 6],
    from: [u8; 6],
}

impl Header {
    fn decode(frame: &[u8]) -> Option<Self> {
        let header = frame.first_chunk::<24>()?;
        let address = |start: usize| header[start..start + 6].try_into().ok();
        Some(Self {
            kind: header[0] >> 2 & 3,
            subtype: header[0] >> 4,
            to: address(4)?,
            from: address(10)?,
        })
    }

    fn is(self, kind: u8, subtype: u8) -> bool {
        self.kind == kind && self.subtype == subtype
    }

    fn is_farewell(self) -> bool {
        self.is(MANAGEMENT, DISASSOCIATION) || self.is(MANAGEMENT, DEAUTHENTICATION)
    }
}

/// Scrive un'impostazione del collegamento con il computer.
fn write_link(bus: &mut impl Bus, setting: u8, value: u16) {
    const CONTROL: u16 = 0x3f8;
    const BUSY: u32 = 1 << 5;
    bus.write16(0x3f4, value);
    bus.write8(CONTROL, setting);
    bus.write8(CONTROL + 3, 0);
    bus.change32(CONTROL, 0, BUSY);
    for _ in 0..20 {
        if bus.read32(CONTROL) & BUSY == 0 {
            return;
        }
        bus.pause(10);
    }
}
