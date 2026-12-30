//! Volumi dei dischi: protocollo del gestore e regole che ne decidono lo stato.
//!
//! Un volume è una partizione, riconosciuta dal suo identificatore anche se il disco cambia posto.
//! **Il protocollo è provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod catalog;
pub mod external;
mod label;

pub use catalog::{Catalog, Ended, Entry, Phase};
pub use label::Label;
use nova_file_protocol::{Access, MAX_PATH};

/// Protocollo tra il gestore e chi lo avvia; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x564f_0001;

/// Indica il programma del servizio dei file. Dati: due argomenti da 8 byte per ogni avvio. Handle: il
/// programma.
pub const SET_PROGRAM: u32 = 1;
/// Aggiunge un disco, o ne ricollega uno perso. Dati: il suo numero, su 4 byte, inferiore a
/// [`MAX_DISKS`]. Handle: un canale verso il disco. Risposta: [`DISK_READY`] o [`REFUSED`].
pub const ADD_DISK: u32 = 2;
/// Chiede un volume. Dati: posizione nell'elenco, su 4 byte. Risposta: [`VOLUME`] o [`END`].
pub const LIST: u32 = 3;
/// Chiede una cartella di un volume, che inizia a essere usato se non lo era. Dati:
/// [`OpenRequest`]. Risposta: [`OPENED`] o [`REFUSED`].
pub const OPEN: u32 = 4;
/// Smette di usare un volume, dopo averne reso permanenti le modifiche. Dati: identificatore.
/// Risposta: [`REFUSED`], oppure [`CLOSED`] quando ha finito.
pub const CLOSE: u32 = 5;

/// Da ora questo volume si può solo leggere: il driver del disco rifiuta ogni scrittura. Dati:
/// identificatore, a cui può seguire `nova_sealed_volume::Seal::encode`: allora il servizio dei file controlla tutto ciò
/// che legge. Risposta: nessuna, oppure [`REFUSED`], anche se il volume è già in uso.
pub const PROTECT: u32 = 13;

/// Apre un volume cifrato di un disco interno, che da allora si usa come gli altri finché il gestore non si chiude o
/// arriva [`LOCK`]. Se il disco sparisce e torna non serve ripetere la frase. Dati: identificatore, i KiB di memoria che il
/// calcolo può occupare, su 4 byte, e la frase, oppure zero e la chiave dei dati. Risposta: [`REFUSED`], oppure [`UNLOCKED`] quando il calcolo è finito.
pub const UNLOCK: u32 = 20;
/// Dimentica la chiave di un volume cifrato, che non dev'essere in uso. Dati: identificatore. Risposta: nessuna, oppure
/// [`REFUSED`].
pub const LOCK: u32 = 22;

/// Aggiunge un driver che consegna dischi collegati a computer acceso, con il protocollo `nova_block::removable`.
/// Il gestore li prende appena arrivano e li usa solo in lettura. Handle: un canale già limitato ai dischi e
/// l'evento che ne segnala di nuovi. Risposta: nessuna, oppure [`REFUSED`]. Per ogni disco segue un
/// [`DISK_READY`]. Dati: nessuno, oppure il numero della scheda che contiene i dischi, su 4 byte, per [`CLOSE_CARD`].
pub const ADD_SOURCE: u32 = 14;
/// Aggiunge un client che può usare i dischi esterni, con il protocollo [`external`]. Handle: il suo canale.
/// Risposta: nessuna, oppure [`REFUSED`].
pub const ADD_CLIENT: u32 = 15;
/// Aggiunge un solo disco, collegato a computer acceso, e lo tratta come quelli di [`ADD_SOURCE`]. Handle: un canale
/// verso il disco. Dati e risposta: come per [`ADD_SOURCE`].
pub const ADD_EXTERNAL_DISK: u32 = 17;
/// Smette di usare i dischi di una scheda, dopo averne reso permanenti le modifiche, e non li apre più. Dati: il suo
/// numero. Risposta: [`CARD_CLOSED`] quando ha finito, oppure [`REFUSED`].
pub const CLOSE_CARD: u32 = 18;
/// Nessuno usa più i dischi di una scheda. Dati: il suo numero, su 4 byte.
pub const CARD_CLOSED: u32 = 19;
/// Un driver aggiunto con [`ADD_SOURCE`] non c'è più, con i suoi dischi.
pub const SOURCE_LOST: u32 = 16;

/// Dati: numero del disco e numero delle partizioni trovate, 4 byte ciascuno.
pub const DISK_READY: u32 = 6;
/// Dati: [`Volume`].
pub const VOLUME: u32 = 7;
pub const END: u32 = 8;
/// Handle: un canale verso la cartella. Si chiude se la cartella o il filesystem non si possono
/// usare.
pub const OPENED: u32 = 9;
/// Dati: [`Refusal`] su un byte.
pub const REFUSED: u32 = 10;
/// Dati: identificatore e un byte, zero se tutte le modifiche sono permanenti.
pub const CLOSED: u32 = 11;
/// Dati: identificatore e un byte, zero se il volume è aperto, altrimenti `nova_file_protocol::owner::Locked`.
pub const UNLOCKED: u32 = 21;
/// Il servizio che conservava la chiave si è interrotto: serve di nuovo la frase. Dati: identificatore.
pub const LOCKED: u32 = 23;
/// Un disco non risponde più. Può arrivare in qualunque momento. Dati: il suo numero, su 4 byte.
pub const DISK_LOST: u32 = 12;

pub const MAX_DISKS: usize = 4;
/// Driver aggiunti con [`ADD_SOURCE`] e client aggiunti con [`ADD_CLIENT`].
pub const MAX_SOURCES: usize = 4;
pub const MAX_CLIENTS: usize = 6;
/// Volumi in uso insieme. Il driver di un disco accoglie altri client, come il gestore stesso.
pub const MAX_ACTIVE: usize = 7;
/// Volumi cifrati aperti insieme.
pub const MAX_UNLOCKED: usize = 2;
/// Volumi conosciuti.
pub const MAX_VOLUMES: usize = 64;

/// Identificatore di una partizione, come sul disco.
pub type Id = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Il volume o il disco non esiste, o il disco è assente.
    Missing,
    /// Il volume si sta chiudendo o si è appena interrotto: si può riprovare tra poco.
    Busy,
    /// Il filesystem non è utilizzabile, oppure il servizio si interrompe sempre.
    Failed,
    /// Il tipo della partizione non è previsto, o il suo identificatore non è unico.
    Unsupported,
    /// Troppi volumi in uso, o memoria esaurita.
    Limit,
    /// Richiesta errata.
    Request,
    /// Il disco non ha una tabella delle partizioni valida.
    Table,
    /// Il volume è cifrato: prima serve [`UNLOCK`].
    Locked,
}

impl Refusal {
    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Missing,
            Self::Busy,
            Self::Failed,
            Self::Unsupported,
            Self::Limit,
            Self::Request,
            Self::Table,
            Self::Locked,
        ]
        .into_iter()
        .find(|refusal| *refusal as u8 == byte)
    }
}

/// Byte occupati al massimo da una [`OpenRequest`].
pub const MAX_OPEN: usize = 17 + MAX_PATH;

/// Dati di [`OPEN`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenRequest<'a> {
    pub id: Id,
    pub access: Access,
    pub path: &'a [u8],
}

impl<'a> OpenRequest<'a> {
    #[must_use]
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (id, rest) = data.split_first_chunk()?;
        let (access, path) = rest.split_first()?;
        (path.len() <= MAX_PATH).then_some(Self {
            id: *id,
            access: Access::from_byte(*access)?,
            path,
        })
    }

    /// Restituisce la parte usata, o `None` se il percorso è troppo lungo.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_OPEN]) -> Option<&'b [u8]> {
        let target = buffer.get_mut(..17 + self.path.len())?;
        target[..16].copy_from_slice(&self.id);
        target[16] = self.access.to_byte();
        target[17..].copy_from_slice(self.path);
        Some(target)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    /// Pronto, ma nessuno lo usa.
    Idle,
    Active,
    Closing,
    /// Il servizio si è interrotto: riparte alla prossima richiesta, passata una breve attesa.
    Interrupted,
    /// Vedere [`Refusal::Failed`]. Si riprova solo ricollegando il disco.
    Failed,
    /// Vedere [`Refusal::Unsupported`].
    Unsupported,
    /// Il disco è assente.
    Missing,
}

impl State {
    fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Idle,
            Self::Active,
            Self::Closing,
            Self::Interrupted,
            Self::Failed,
            Self::Unsupported,
            Self::Missing,
        ]
        .into_iter()
        .find(|state| *state as u8 == byte)
    }
}

/// Descrizione di un volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub id: Id,
    /// Tipo della partizione.
    pub kind: Id,
    pub disk: u32,
    /// Posizione nella tabella delle partizioni, da zero.
    pub number: u32,
    pub sectors: u64,
    pub state: State,
    /// Cambia ogni volta che il disco viene collegato: chi non ha visto toglierlo lo scopre da qui.
    pub connection: u32,
}

impl Volume {
    pub const LENGTH: usize = 53;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..16].copy_from_slice(&self.id);
        data[16..32].copy_from_slice(&self.kind);
        data[32..36].copy_from_slice(&self.disk.to_le_bytes());
        data[36..40].copy_from_slice(&self.number.to_le_bytes());
        data[40..48].copy_from_slice(&self.sectors.to_le_bytes());
        data[48] = self.state as u8;
        data[49..].copy_from_slice(&self.connection.to_le_bytes());
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (id, rest) = data.split_first_chunk()?;
        let (kind, rest) = rest.split_first_chunk()?;
        let (disk, rest) = rest.split_first_chunk()?;
        let (number, rest) = rest.split_first_chunk()?;
        let (sectors, rest) = rest.split_first_chunk()?;
        let (state, connection) = rest.split_first()?;
        Some(Self {
            id: *id,
            kind: *kind,
            disk: u32::from_le_bytes(*disk),
            number: u32::from_le_bytes(*number),
            sectors: u64::from_le_bytes(*sectors),
            state: State::from_byte(*state)?,
            connection: u32::from_le_bytes(connection.try_into().ok()?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_conversion() {
        let volume = Volume {
            id: core::array::from_fn(|index| index as u8),
            kind: [7; 16],
            disk: 1,
            number: 0x0203_0405,
            sectors: 0x0607_0809_0a0b_0c0d,
            state: State::Missing,
            connection: 9,
        };
        let mut data = volume.encode();
        assert_eq!(Volume::decode(&data), Some(volume));
        assert_eq!(Volume::decode(&data[..52]), None);
        data[48] = 7;
        assert_eq!(Volume::decode(&data), None);

        let request = OpenRequest {
            id: volume.id,
            access: Access::READ,
            path: b"documenti/lettere",
        };
        let mut buffer = [0; MAX_OPEN];
        let data = request.encode(&mut buffer).unwrap();
        assert_eq!(OpenRequest::decode(data), Some(request));
        assert_eq!(OpenRequest::decode(&data[..16]), None);
        let long = OpenRequest {
            path: &[b'a'; MAX_PATH + 1],
            ..request
        };
        assert_eq!(long.encode(&mut buffer), None);
        assert_eq!(OpenRequest::decode(&[1; 18 + MAX_PATH]), None);
        assert_eq!(OpenRequest::decode(&[4; 17]), None);
        assert_eq!(Refusal::from_byte(8), None);
        assert_eq!(Refusal::from_byte(7), Some(Refusal::Locked));
    }
}
