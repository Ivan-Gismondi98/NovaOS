//! Protocollo tra il servizio audio e i programmi che lo usano.
//!
//! I programmi formano un albero: chi ha un canale ne può chiedere altri con [`Request::Share`], e ne
//! controlla volume e permessi. Volume e permessi di un programma valgono anche per tutti quelli che ha
//! creato, che quindi non possono aggirarli.
//!
//! Il suono passa da porte uguali a quelle delle schede, vedere `nova-sound`, più un canale senza
//! messaggi: chi lo chiude lascia la porta.

#![no_std]
#![forbid(unsafe_code)]

use nova_sound::{Direction, Name};

/// Nome del servizio.
pub const SERVICE: &str = "audio";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4155_0002;
/// Byte di una richiesta, al massimo.
pub const MAX_LENGTH: usize = 8;
/// Byte di una risposta, al massimo.
pub const MAX_ANSWER: usize = Device::LENGTH + Name::MAX;

/// Tipi delle risposte.
pub mod reply {
    /// Handle: memoria della porta, evento da segnalare al servizio, evento segnalato dal servizio e
    /// canale che indica la chiusura.
    pub const OPENED: u32 = 1;
    /// Dati: numero del nuovo programma, su 4 byte. Handle: il suo canale, assente se non c'è posto.
    pub const SHARED: u32 = 2;
    /// Dati: [`super::Status`].
    pub const STATUS: u32 = 3;
    /// Richiesta eseguita.
    pub const DONE: u32 = 4;
    /// Dati: [`super::Refusal`], su un byte.
    pub const REFUSED: u32 = 5;
    /// Dati: [`super::Device`].
    pub const DEVICE: u32 = 6;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Richiesta errata.
    Request = 1,
    /// Il programma non ha il permesso.
    Denied = 2,
    /// Troppe porte aperte.
    Full = 3,
    /// Il computer non ha un'uscita o un ingresso adatto.
    NoDevice = 4,
    /// Il programma indicato non esiste o non è stato creato da chi lo indica, oppure il dispositivo non c'è.
    NotFound = 5,
}

impl Refusal {
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let all = [
            Self::Request,
            Self::Denied,
            Self::Full,
            Self::NoDevice,
            Self::NotFound,
        ];
        let &[code] = data else {
            return None;
        };
        all.into_iter().find(|refusal| *refusal as u8 == code)
    }
}

/// Che cosa può fare un programma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub can_play: bool,
    /// Usare il microfono.
    pub can_record: bool,
    /// Cambiare il volume di tutto il computer.
    pub can_control: bool,
}

impl Access {
    pub const ALL: Self = Self {
        can_play: true,
        can_record: true,
        can_control: true,
    };

    /// Solo ciò che entrambi consentono.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self {
            can_play: self.can_play && other.can_play,
            can_record: self.can_record && other.can_record,
            can_control: self.can_control && other.can_control,
        }
    }

    fn encode(self) -> u8 {
        u8::from(self.can_play) | u8::from(self.can_record) << 1 | u8::from(self.can_control) << 2
    }

    fn decode(flags: u8) -> Option<Self> {
        (flags < 8).then_some(Self {
            can_play: flags & 1 != 0,
            can_record: flags & 2 != 0,
            can_control: flags & 4 != 0,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    /// Da 0 a [`Self::MAX`].
    level: u8,
    pub is_muted: bool,
}

impl Volume {
    pub const MAX: u8 = 100;
    /// Il suono passa senza modifiche.
    pub const FULL: Self = Self {
        level: Self::MAX,
        is_muted: false,
    };

    /// `None` se `level` supera [`Self::MAX`].
    #[must_use]
    pub fn new(level: u8, is_muted: bool) -> Option<Self> {
        (level <= Self::MAX).then_some(Self { level, is_muted })
    }

    #[must_use]
    pub fn level(self) -> u8 {
        self.level
    }
}

/// Regolazione di bassi e acuti, in decibel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tone {
    bass: i8,
    treble: i8,
}

impl Tone {
    /// Ogni valore va da `-MAX` a `MAX`.
    pub const MAX: i8 = 12;
    /// Il suono passa senza modifiche.
    pub const FLAT: Self = Self { bass: 0, treble: 0 };

    /// `None` se un valore supera i limiti.
    #[must_use]
    pub fn new(bass: i8, treble: i8) -> Option<Self> {
        let is_valid = |level| (-Self::MAX..=Self::MAX).contains(&level);
        (is_valid(bass) && is_valid(treble)).then_some(Self { bass, treble })
    }

    #[must_use]
    pub fn bass(self) -> i8 {
        self.bass
    }

    #[must_use]
    pub fn treble(self) -> i8 {
        self.treble
    }
}

/// Come si comporta un programma quando parla il lettore dello schermo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// Il suo suono non cambia.
    #[default]
    Ordinary = 0,
    /// È la voce del lettore dello schermo.
    Voice = 1,
    /// Si abbassa mentre parla [`Self::Voice`].
    Yielding = 2,
}

impl Role {
    fn decode(code: u8) -> Option<Self> {
        let all = [Self::Ordinary, Self::Voice, Self::Yielding];
        all.into_iter().find(|role| *role as u8 == code)
    }
}

/// Da dove viene il suono, rispetto a chi ascolta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position(i8);

impl Position {
    /// Tutto a destra. Tutto a sinistra è `-MAX`.
    pub const MAX: i8 = 100;
    /// Il suono passa senza modifiche.
    pub const CENTER: Self = Self(0);

    /// `None` se `value` supera i limiti.
    #[must_use]
    pub fn new(value: i8) -> Option<Self> {
        (-Self::MAX..=Self::MAX)
            .contains(&value)
            .then_some(Self(value))
    }

    #[must_use]
    pub fn value(self) -> i8 {
        self.0
    }

    /// Spostamento complessivo, che si ferma ai lati.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0).clamp(-Self::MAX, Self::MAX))
    }
}

/// Indica tutto il computer, al posto del numero di un programma.
pub const WHOLE: u32 = 0;
/// Lascia scegliere il dispositivo al servizio, al posto del suo numero.
pub const AUTOMATIC: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Apre una porta per riprodurre. Risposta: [`reply::OPENED`].
    Play,
    /// Apre una porta per registrare. Risposta: [`reply::OPENED`].
    Record,
    /// Crea un programma, con al massimo i permessi di chi lo chiede. Risposta: [`reply::SHARED`].
    Share(Access),
    /// Cambia il volume di un programma creato da chi lo chiede, oppure di [`WHOLE`]. Risposta:
    /// [`reply::DONE`].
    SetVolume(u32, Volume),
    /// Cambia i permessi di un programma creato da chi lo chiede. Le porte non più permesse si chiudono
    /// subito. Risposta: [`reply::DONE`].
    SetAccess(u32, Access),
    /// Cambia bassi e acuti di tutto il computer. Serve [`Access::can_control`]. Risposta:
    /// [`reply::DONE`].
    SetTone(Tone),
    /// Sposta a sinistra o a destra il suono di un programma creato da chi lo chiede. Risposta:
    /// [`reply::DONE`].
    SetPosition(u32, Position),
    /// Chiede lo stato di un programma creato da chi lo chiede, oppure di [`WHOLE`]. Risposta:
    /// [`reply::STATUS`].
    Status(u32),
    /// Chiede il dispositivo in questa posizione, dalla zero. Serve [`Access::can_control`]. Risposta:
    /// [`reply::DEVICE`], oppure [`Refusal::NotFound`] dopo l'ultimo.
    Device(u8),
    /// Sceglie il dispositivo con cui riprodurre o registrare, finché non viene tolto, oppure [`AUTOMATIC`].
    /// Serve [`Access::can_control`]. Risposta: [`reply::DONE`].
    Choose(Direction, u32),
    /// Cambia il ruolo di chi lo chiede e di chi ha creato. Per [`Role::Voice`] serve [`Access::can_control`]. Risposta:
    /// [`reply::DONE`].
    SetRole(Role),
}

impl Request {
    /// Restituisce il tipo del messaggio e la lunghezza dei dati, scritti all'inizio di `data`.
    pub fn encode(self, data: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut with_target = |target: u32, rest: &[u8]| {
            data[..4].copy_from_slice(&target.to_le_bytes());
            data[4..4 + rest.len()].copy_from_slice(rest);
            4 + rest.len()
        };
        match self {
            Self::Play => (1, 0),
            Self::Record => (2, 0),
            Self::Share(access) => {
                data[0] = access.encode();
                (3, 1)
            }
            Self::SetVolume(target, volume) => (
                4,
                with_target(target, &[volume.level, volume.is_muted.into()]),
            ),
            Self::SetAccess(target, access) => (5, with_target(target, &[access.encode()])),
            Self::Status(target) => (6, with_target(target, &[])),
            Self::SetTone(tone) => {
                data[..2].copy_from_slice(&[tone.bass as u8, tone.treble as u8]);
                (7, 2)
            }
            Self::SetPosition(target, position) => (8, with_target(target, &[position.0 as u8])),
            Self::Device(position) => {
                data[0] = position;
                (9, 1)
            }
            Self::Choose(direction, device) => (10, with_target(device, &direction.encode())),
            Self::SetRole(role) => {
                data[0] = role as u8;
                (11, 1)
            }
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (1, []) => return Some(Self::Play),
            (2, []) => return Some(Self::Record),
            (9, &[position]) => return Some(Self::Device(position)),
            (11, &[role]) => return Role::decode(role).map(Self::SetRole),
            (3, &[flags]) => return Access::decode(flags).map(Self::Share),
            (7, &[bass, treble]) => {
                return Tone::new(bass as i8, treble as i8).map(Self::SetTone);
            }
            _ => {}
        }
        let (target, rest) = data.split_first_chunk()?;
        let target = u32::from_le_bytes(*target);
        match (kind, rest) {
            (4, &[level, muted @ 0..=1]) => {
                Volume::new(level, muted == 1).map(|volume| Self::SetVolume(target, volume))
            }
            (5, &[flags]) => Access::decode(flags).map(|access| Self::SetAccess(target, access)),
            (6, []) => Some(Self::Status(target)),
            (8, &[value]) => {
                Position::new(value as i8).map(|position| Self::SetPosition(target, position))
            }
            (10, direction) => {
                Direction::decode(direction).map(|direction| Self::Choose(direction, target))
            }
            _ => None,
        }
    }
}

/// Dispositivo che riproduce o registra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    /// Mai zero. Se lo si toglie e ricollega, cambia.
    pub number: u32,
    pub playback: Use,
    pub capture: Use,
    /// È collegato da fuori, per esempio tramite USB.
    pub is_removable: bool,
    /// Scelto dal produttore. Di solito vuoto per una scheda del computer.
    pub name: Name,
}

/// Uso di un dispositivo in una direzione.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Use {
    /// Il dispositivo non ha questa direzione.
    #[default]
    Absent,
    /// È in uso un altro.
    Available,
    /// È in uso, scelto dal servizio.
    Automatic,
    /// È in uso perché qualcuno lo ha scelto.
    Chosen,
}

impl Use {
    fn decode(code: u8) -> Option<Self> {
        let all = [Self::Absent, Self::Available, Self::Automatic, Self::Chosen];
        all.into_iter().find(|used| *used as u8 == code)
    }
}

impl Device {
    /// Byte prima del nome.
    const LENGTH: usize = 7;

    /// Restituisce la lunghezza dei dati, scritti all'inizio di `data`.
    pub fn encode(&self, data: &mut [u8; MAX_ANSWER]) -> usize {
        let name = self.name.as_str().as_bytes();
        let end = Self::LENGTH + name.len();
        data[..4].copy_from_slice(&self.number.to_le_bytes());
        data[4..Self::LENGTH].copy_from_slice(&[
            self.playback as u8,
            self.capture as u8,
            self.is_removable.into(),
        ]);
        data[Self::LENGTH..end].copy_from_slice(name);
        end
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (number, rest) = data.split_first_chunk()?;
        let &[playback, capture, removable @ 0..=1, ref name @ ..] = rest else {
            return None;
        };
        Some(Self {
            number: u32::from_le_bytes(*number),
            playback: Use::decode(playback)?,
            capture: Use::decode(capture)?,
            is_removable: removable == 1,
            name: Name::decode(name),
        })
    }
}

/// Stato di un programma e di quelli che ha creato, oppure di tutto il computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// Per tutto il computer, ciò che la scheda consente.
    pub access: Access,
    pub volume: Volume,
    /// Ha porte aperte per riprodurre.
    pub is_playing: bool,
    /// Sta usando il microfono.
    pub is_recording: bool,
    /// Per tutto il computer, quante volte la scheda è rimasta senza suono per un momento, perché un
    /// programma o il servizio erano in ritardo. Dopo il massimo ricomincia da zero.
    pub interruptions: u32,
}

impl Status {
    pub const LENGTH: usize = 8;

    #[must_use]
    pub fn encode(self) -> [u8; Self::LENGTH] {
        let [a, b, c, d] = self.interruptions.to_le_bytes();
        [
            self.access.encode(),
            self.volume.level,
            self.volume.is_muted.into(),
            u8::from(self.is_playing) | u8::from(self.is_recording) << 1,
            a,
            b,
            c,
            d,
        ]
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let &[
            access,
            level,
            muted @ 0..=1,
            activity @ 0..=3,
            ref interruptions @ ..,
        ] = data
        else {
            return None;
        };
        Some(Self {
            access: Access::decode(access)?,
            volume: Volume::new(level, muted == 1)?,
            is_playing: activity & 1 != 0,
            is_recording: activity & 2 != 0,
            interruptions: u32::from_le_bytes(interruptions.try_into().ok()?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MUTED: Volume = Volume {
        level: 30,
        is_muted: true,
    };
    const PLAY: Access = Access {
        can_play: true,
        can_record: false,
        can_control: false,
    };

    #[test]
    fn requests_survive_the_round_trip() {
        for request in [
            Request::Play,
            Request::Record,
            Request::Share(PLAY),
            Request::SetVolume(7, MUTED),
            Request::SetVolume(WHOLE, Volume::FULL),
            Request::SetAccess(u32::MAX, Access::ALL),
            Request::Status(3),
            Request::SetTone(Tone::new(-12, 12).unwrap()),
            Request::SetPosition(4, Position::new(-100).unwrap()),
            Request::Device(3),
            Request::Choose(Direction::Capture, 9),
            Request::Choose(Direction::Playback, AUTOMATIC),
            Request::SetRole(Role::Ordinary),
            Request::SetRole(Role::Voice),
            Request::SetRole(Role::Yielding),
        ] {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut data);
            assert_eq!(Request::decode(kind, &data[..length]), Some(request));
            assert_eq!(Request::decode(kind, &data[..length + 1]), None);
        }
    }

    #[test]
    fn wrong_requests_are_refused() {
        for (kind, data) in [
            (0, &[][..]),
            (7, &[0; 4]),
            (3, &[8]),
            (3, &[]),
            (4, &[1, 0, 0, 0, 101, 0]),
            (4, &[1, 0, 0, 0, 100, 2]),
            (5, &[1, 0, 0, 0, 255]),
            (6, &[1, 0, 0]),
            (7, &[13, 0]),
            (7, &[0, 128]),
            (8, &[1, 0, 0, 0, 101]),
            (8, &[1, 0, 0, 0, 128]),
            (9, &[]),
            (10, &[1, 0, 0, 0, 2]),
            (11, &[]),
            (11, &[3]),
            (12, &[]),
        ] {
            assert_eq!(Request::decode(kind, data), None);
        }
    }

    #[test]
    fn statuses_and_refusals_survive_the_round_trip() {
        for (is_playing, is_recording) in [(false, true), (true, false), (true, true)] {
            let status = Status {
                access: PLAY,
                volume: MUTED,
                is_playing,
                is_recording,
                interruptions: 0x0102_0304,
            };
            assert_eq!(Status::decode(&status.encode()), Some(status));
        }
        for data in [
            &[0; 7][..],
            &[0; 9],
            &[8, 0, 0, 0, 0, 0, 0, 0],
            &[0, 101, 0, 0, 0, 0, 0, 0],
            &[0, 0, 2, 0, 0, 0, 0, 0],
            &[0, 0, 0, 4, 0, 0, 0, 0],
        ] {
            assert_eq!(Status::decode(data), None);
        }
        assert_eq!(Refusal::decode(&[2]), Some(Refusal::Denied));
        assert_eq!(Refusal::decode(&[0]), None);
        assert_eq!(Refusal::decode(&[6]), None);
    }

    #[test]
    fn devices_survive_the_round_trip() {
        for name in ["", "Cuffie"] {
            let device = Device {
                number: 5,
                playback: Use::Chosen,
                capture: Use::Available,
                is_removable: true,
                name: Name::new(name.chars()),
            };
            let mut data = [0; MAX_ANSWER];
            let length = device.encode(&mut data);
            assert_eq!(Device::decode(&data[..length]), Some(device));
        }
        for data in [&[0; 6][..], &[1, 0, 0, 0, 4, 0, 0], &[1, 0, 0, 0, 0, 0, 2]] {
            assert_eq!(Device::decode(data), None);
        }
    }

    #[test]
    fn access_can_only_shrink() {
        assert_eq!(Access::ALL.and(PLAY), PLAY);
        assert_eq!(PLAY.and(Access::ALL), PLAY);
        assert_eq!(PLAY.and(Access::default()), Access::default());
    }
}
