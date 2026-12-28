//! Protocollo con cui una sessione usa i dischi esterni, come le chiavette.
//!
//! Mostra soltanto quelli. Un volume si apre in sola lettura, tranne che con [`CHANGE`], e un disco si cancella o si
//! divide solo con [`PREPARE`], [`CREATE`] e [`DELETE`]. Il servizio è [`SERVICE`].

pub const SERVICE: &str = "dischi-esterni";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4544_0001;

/// Chiede di sapere quando un disco viene collegato o tolto. Risposta: [`WATCHING`]. Vale solo l'ultima richiesta
/// di ogni canale.
pub const WATCH: u32 = 1;
/// Chiede un volume. Dati: posizione nell'elenco, su 4 byte. Risposta: [`VOLUME`] o [`END`].
pub const LIST: u32 = 2;
/// Chiede la cartella principale di un volume. Dati: identificatore. Risposta: [`OPENED`] o [`REFUSED`].
pub const OPEN: u32 = 3;

/// Come [`OPEN`], ma la cartella si può modificare. Non vale per NTFS, né mentre qualcuno usa il volume in sola
/// lettura.
pub const CHANGE: u32 = 4;
/// Smette di usare un volume, per tutti, dopo averne reso permanenti le modifiche. Dati: identificatore. Risposta:
/// [`CLOSING`] o [`REFUSED`]. Quando ha finito lo stato del volume cambia, e l'evento di [`WATCH`] viene segnalato.
pub const CLOSE: u32 = 5;
/// Chiede un altro canale, da consegnare a un programma fidato, che non permette [`REPAIR`]. Risposta: [`OPENED`] o
/// [`REFUSED`].
pub const SHARE: u32 = 6;
/// Chiede un disco, anche se non contiene volumi. Dati: posizione nell'elenco, su 4 byte. Risposta: [`DISK`] o
/// [`END`].
pub const LIST_DISKS: u32 = 7;
/// **Cancella un disco** e vi crea un volume vuoto. Dati: [`Disk::key`], il formato, su un byte, e il nome, un
/// [`crate::Label`] in UTF-8 che può mancare. Risposta: [`PREPARING`] o [`REFUSED`]. Quando ha finito lo stato del disco cambia, e l'evento di [`WATCH`] viene segnalato.
pub const PREPARE: u32 = 8;
/// Chiede il nome di un volume. Dati: identificatore. Risposta: [`NAMED`] o [`REFUSED`].
pub const NAME: u32 = 9;
/// Chiede quante volte un volume ha smesso di essere usato, di solito perché il disco è stato tolto, prima che le
/// modifiche fossero permanenti. Risposta: [`LOST`]. Quando succede l'evento di [`WATCH`] viene segnalato.
pub const LOSSES: u32 = 10;
/// Chiede uno spazio libero di un disco con una tabella GPT. Dati: [`Disk::key`] e la posizione nell'elenco, su 4 byte.
/// Risposta: [`FREE_AREA`], [`END`] o [`REFUSED`].
pub const LIST_FREE: u32 = 11;
/// Crea un volume vuoto in uno spazio libero, senza toccare gli altri. Dati: [`Disk::key`], [`Area`], il formato, su un
/// byte, e il nome, come per [`PREPARE`]. Risposta: come per [`PREPARE`], e come allora i volumi del disco risultano assenti finché non ha finito.
pub const CREATE: u32 = 12;
/// **Elimina un volume** dalla tabella del suo disco, e con lui i suoi file. Dati: identificatore e
/// [`crate::Volume::connection`], su 4 byte. Risposta: [`DELETED`] o [`REFUSED`].
pub const DELETE: u32 = 13;
/// Chiede di riparare un volume ext4 che nessuno sta usando. Dati: come per [`DELETE`]. Risposta: [`REPAIRING`] o
/// [`REFUSED`]. Intanto il volume risulta in uso, e il suo disco non si può cancellare né dividere.
pub const REPAIR: u32 = 14;
/// Come [`SHARE`], ma il nuovo canale permette anche [`REPAIR`]. Va dato soltanto al programma che ripara.
pub const SHARE_REPAIR: u32 = 15;

/// Chiede fin dove si può allungare un volume ext4. Dati: come per [`DELETE`]. Risposta: [`FREE_AREA`], con l'inizio del
/// volume e la sua lunghezza massima, uguale a quella attuale se dopo non c'è spazio libero, o [`REFUSED`].
pub const ROOM: u32 = 16;
/// Allunga la partizione di un volume ext4 nello spazio libero che la segue. **Il filesystem resta come prima**: spetta a chi
/// chiede ingrandirlo, dopo averlo preso con [`REPAIR`]. Serve lo stesso diritto. Dati: come per [`DELETE`], poi la
/// lunghezza nuova in settori, su 8 byte, multiplo di 1 MiB. Risposta: [`EXTENDED`] o [`REFUSED`].
pub const EXTEND: u32 = 17;

/// Handle: un evento, segnalato a ogni cambiamento.
pub const WATCHING: u32 = 1;
/// Dati: [`crate::Volume`].
pub const VOLUME: u32 = 2;
pub const END: u32 = 3;
/// Handle: un canale verso la cartella. Si chiude se il filesystem non si può usare, o quando il disco viene tolto.
pub const OPENED: u32 = 4;
pub const CLOSING: u32 = 6;
/// Dati: [`crate::Refusal`] su un byte.
pub const REFUSED: u32 = 5;
/// Dati: [`Disk`].
pub const DISK: u32 = 7;
pub const PREPARING: u32 = 8;
/// Dati: il nome in UTF-8, vuoto se il volume non ne ha, lungo al massimo [`MAX_NAME`] byte.
pub const NAMED: u32 = 9;
/// Dati: [`Losses`].
pub const LOST: u32 = 10;
/// Dati: [`Area`].
pub const FREE_AREA: u32 = 11;
pub const DELETED: u32 = 12;
/// Handle: un canale verso la partizione, con il protocollo del disco, e uno da chiudere quando la riparazione è finita e
/// il primo non si usa più. Il gestore lo chiude se il disco viene tolto.
pub const REPAIRING: u32 = 13;
pub const EXTENDED: u32 = 14;

/// Basta per tutti i nomi previsti da FAT, exFAT ed ext4, e per i primi 32 caratteri di uno NTFS.
pub const MAX_NAME: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DiskState {
    /// Contiene almeno una partizione.
    Readable,
    /// Vuoto, danneggiato, oppure con un contenuto sconosciuto.
    Unreadable,
    /// Si sta cancellando o dividendo, dopo una richiesta [`PREPARE`] o [`CREATE`].
    Preparing,
}

/// Che cosa creare su un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Format {
    /// Si usa anche con altri sistemi.
    ExFat = 1,
    /// Conserva le copie di sicurezza.
    Ext4 = 2,
}

impl Format {
    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        [Self::ExFat, Self::Ext4]
            .into_iter()
            .find(|format| *format as u8 == byte)
    }

    /// Settori del disco più piccolo che si può preparare. Con meno resterebbe poco spazio per i file.
    #[must_use]
    pub fn minimum(self) -> u64 {
        const MIB: u64 = (1 << 20) / 512;
        match self {
            Self::ExFat => 16 * MIB,
            Self::Ext4 => 64 * MIB,
        }
    }

    /// Settori del volume più piccolo che si può creare: la tabella occupa il primo e l'ultimo MiB del disco.
    #[must_use]
    pub fn smallest_volume(self) -> u64 {
        const TABLE: u64 = 2 * (1 << 20) / 512;
        self.minimum() - TABLE
    }
}

/// Parte di un disco, in settori da 512 byte. Quelle di [`LIST_FREE`], con risposta [`FREE_AREA`] iniziano e finiscono a un multiplo di 1 MiB, e così
/// devono fare quelle di [`CREATE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub first: u64,
    pub sectors: u64,
}

impl Area {
    pub const LENGTH: usize = 16;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..8].copy_from_slice(&self.first.to_le_bytes());
        data[8..].copy_from_slice(&self.sectors.to_le_bytes());
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (first, sectors) = data.split_first_chunk()?;
        Some(Self {
            first: u64::from_le_bytes(*first),
            sectors: u64::from_le_bytes(sectors.try_into().ok()?),
        })
    }
}

/// Modifiche perse dall'avvio del gestore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Losses {
    /// Volte in cui è successo: chi vede il numero aumentare avvisa l'utente.
    pub count: u32,
    /// Volume dell'ultima volta.
    pub volume: crate::Id,
}

impl Losses {
    pub const LENGTH: usize = 20;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..4].copy_from_slice(&self.count.to_le_bytes());
        data[4..].copy_from_slice(&self.volume);
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (count, volume) = data.split_first_chunk()?;
        Some(Self {
            count: u32::from_le_bytes(*count),
            volume: volume.try_into().ok()?,
        })
    }
}

/// Descrizione di un disco esterno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disk {
    /// Lo stesso numero dei suoi volumi.
    pub number: u32,
    /// Cambia ogni volta che un disco viene collegato o preparato.
    pub connection: u32,
    pub sectors: u64,
    pub state: DiskState,
}

/// Riconosce un disco: se intanto è stato sostituito, anche con uno uguale, non corrisponde più.
pub type Key = [u8; 16];

impl Disk {
    pub const LENGTH: usize = 17;

    #[must_use]
    pub fn key(&self) -> Key {
        let mut key = [0; 16];
        key[..4].copy_from_slice(&self.number.to_le_bytes());
        key[4..8].copy_from_slice(&self.connection.to_le_bytes());
        key[8..].copy_from_slice(&self.sectors.to_le_bytes());
        key
    }

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..16].copy_from_slice(&self.key());
        data[16] = self.state as u8;
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (number, rest) = data.split_first_chunk()?;
        let (connection, rest) = rest.split_first_chunk()?;
        let (sectors, state) = rest.split_first_chunk()?;
        let [state] = state else {
            return None;
        };
        let states = [
            DiskState::Readable,
            DiskState::Unreadable,
            DiskState::Preparing,
        ];
        Some(Self {
            number: u32::from_le_bytes(*number),
            connection: u32::from_le_bytes(*connection),
            sectors: u64::from_le_bytes(*sectors),
            state: states.into_iter().find(|known| *known as u8 == *state)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disks_survive_the_conversion() {
        let disk = Disk {
            number: 1,
            connection: 0x0203_0405,
            sectors: 0x0607_0809_0a0b_0c0d,
            state: DiskState::Preparing,
        };
        let mut data = disk.encode();
        assert_eq!(Disk::decode(&data), Some(disk));
        assert_eq!(data[..16], disk.key());
        assert_eq!(Disk::decode(&data[..16]), None);
        data[16] = 3;
        assert_eq!(Disk::decode(&data), None);
    }

    #[test]
    fn areas_survive_the_conversion() {
        let area = Area {
            first: 0x0102_0304_0506_0708,
            sectors: 0x1112_1314_1516_1718,
        };
        let data = area.encode();
        assert_eq!(Area::decode(&data), Some(area));
        assert_eq!(Area::decode(&data[1..]), None);
        assert_eq!(Area::decode(&[]), None);
    }

    #[test]
    fn losses_survive_the_conversion() {
        let losses = Losses {
            count: 0x0102_0304,
            volume: core::array::from_fn(|index| index as u8),
        };
        let data = losses.encode();
        assert_eq!(Losses::decode(&data), Some(losses));
        assert_eq!(Losses::decode(&data[1..]), None);
        assert_eq!(Losses::decode(&[]), None);
    }

    #[test]
    fn only_known_formats_are_read() {
        let known = (0..=u8::MAX).filter_map(Format::from_byte);
        assert!(known.eq([Format::ExFat, Format::Ext4]));
    }
}
