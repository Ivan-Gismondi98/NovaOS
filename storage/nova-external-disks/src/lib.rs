//! Accesso dei programmi ai dischi esterni, come le chiavette. Si leggono e, tranne quelli NTFS, si possono
//! anche modificare. Un disco si può anche cancellare e preparare da capo.
//!
//! Una sessione riceve il canale come servizio [`SERVICE`] e decide quali applicazioni raggiungono le cartelle.

#![no_std]
#![forbid(unsafe_code)]

use core::fmt;
use core::time::Duration;

use nova_rt::MAX_HANDLES;
use nova_rt::ipc::{Channel, Event, Handle, Message};
use nova_volumes::external::{
    CHANGE, CLOSE, CLOSING, CREATE, DELETE, DELETED, DISK, END, EXTEND, EXTENDED, FREE_AREA, LIST,
    LIST_DISKS, LIST_FREE, LOSSES, LOST, MAX_NAME, NAME, NAMED, OPEN, OPENED, PREPARE, PREPARING,
    PROTOCOL, REFUSED, REPAIR, REPAIRING, ROOM, SHARE, SHARE_REPAIR, VOLUME, WATCH, WATCHING,
};

pub use nova_volumes::external::{Area, Disk, DiskState, Format, Losses, SERVICE};
pub use nova_volumes::{Id, Label, Refusal, State, Volume};

/// Supera il tempo che il driver concede a un disco lento.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il gestore ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il gestore non risponde, non rispetta il protocollo oppure non c'è più.
    Unavailable,
}

/// Nome di un volume.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    text: [u8; MAX_NAME],
    length: usize,
}

impl Name {
    #[must_use]
    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.text[..self.length]).unwrap_or_default()
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(formatter)
    }
}

/// Un volume affidato a chi lo ripara. Nessun altro lo può usare finché non viene eliminato.
#[derive(Debug)]
pub struct Repair {
    /// Canale verso la partizione, con il protocollo dei dischi. Va chiuso prima di eliminare la riparazione.
    pub partition: Channel,
    /// Il gestore lo chiude se il disco viene tolto.
    pub end: Channel,
}

/// Gestore dei dischi esterni.
#[derive(Debug)]
pub struct ExternalDisks(pub Channel);

impl ExternalDisks {
    /// Evento segnalato quando un disco viene collegato o tolto. Quello chiesto in precedenza non vale più.
    pub fn watch(&self) -> Result<Event, Error> {
        match self.ask(WATCH, &[], &mut [0; Volume::LENGTH])? {
            (WATCHING, _, Some(event)) => Ok(Event(event)),
            _ => Err(Error::Unavailable),
        }
    }

    /// Volume in questa posizione dell'elenco, che comprende solo i dischi collegati.
    pub fn volume(&self, index: u32) -> Result<Option<Volume>, Error> {
        let mut data = [0; Volume::LENGTH];
        match self.ask(LIST, &index.to_le_bytes(), &mut data)? {
            (VOLUME, length, _) => {
                let volume = Volume::decode(&data[..length]);
                volume.map(Some).ok_or(Error::Unavailable)
            }
            (END, ..) => Ok(None),
            _ => Err(Error::Unavailable),
        }
    }

    /// Nome dato al volume da chi l'ha creato, vuoto se non ne ha. Lo può aver scelto chiunque: serve a riconoscere
    /// il disco, non a fidarsene. Va letto una volta per ogni collegamento, perché si trova sul disco.
    pub fn name(&self, id: &Id) -> Result<Name, Error> {
        let mut text = [0; MAX_NAME];
        match self.ask(NAME, id, &mut text)? {
            (NAMED, length, _) if str::from_utf8(&text[..length]).is_ok() => {
                Ok(Name { text, length })
            }
            _ => Err(Error::Unavailable),
        }
    }

    /// Quante volte si sono perse modifiche perché un disco è stato tolto senza chiuderlo. Quando il numero aumenta
    /// l'utente va avvisato: gli ultimi file scritti possono mancare o non essere completi.
    pub fn losses(&self) -> Result<Losses, Error> {
        let mut data = [0; Losses::LENGTH];
        match self.ask(LOSSES, &[], &mut data)? {
            (LOST, length, _) => Losses::decode(&data[..length]).ok_or(Error::Unavailable),
            _ => Err(Error::Unavailable),
        }
    }

    /// Canale verso la cartella principale di un volume, con il protocollo dei file. Si chiude se il filesystem non
    /// si può usare, o quando il disco viene tolto.
    pub fn open(&self, id: &Id) -> Result<Channel, Error> {
        self.channel(OPEN, id)
    }

    /// Come [`Self::open`], ma la cartella si può modificare. Il rifiuto è [`Refusal::Unsupported`] se il volume è
    /// NTFS e [`Refusal::Busy`] se qualcuno lo usa in sola lettura. Alla fine va chiuso con [`Self::close`].
    pub fn open_to_change(&self, id: &Id) -> Result<Channel, Error> {
        self.channel(CHANGE, id)
    }

    /// Smette di usare un volume, per tutti, e ne rende permanenti le modifiche. Ha finito quando lo stato non è più
    /// [`State::Active`] o [`State::Closing`].
    pub fn close(&self, id: &Id) -> Result<(), Error> {
        match self.ask(CLOSE, id, &mut [0; Volume::LENGTH])? {
            (CLOSING, ..) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    /// Disco in questa posizione dell'elenco, che comprende anche quelli vuoti o illeggibili.
    pub fn disk(&self, index: u32) -> Result<Option<Disk>, Error> {
        let mut data = [0; Volume::LENGTH];
        match self.ask(LIST_DISKS, &index.to_le_bytes(), &mut data)? {
            (DISK, length, _) => {
                let disk = Disk::decode(&data[..length]);
                disk.map(Some).ok_or(Error::Unavailable)
            }
            (END, ..) => Ok(None),
            _ => Err(Error::Unavailable),
        }
    }

    /// **Cancella un disco** e vi crea un solo volume vuoto. Va chiamato dopo aver mostrato all'utente quale disco e che
    /// cosa contiene, e averne avuto la conferma.
    ///
    /// Il rifiuto è [`Refusal::Missing`] se intanto il disco è cambiato, [`Refusal::Busy`] se un suo volume è in uso e
    /// [`Refusal::Unsupported`] se è protetto o troppo piccolo. Ha finito quando lo stato non è più
    /// [`DiskState::Preparing`]: se è [`DiskState::Unreadable`] non è riuscito, e si può ripetere.
    pub fn prepare(&self, disk: &Disk, format: Format, label: &Label) -> Result<(), Error> {
        let mut data = disk.key().to_vec();
        data.push(format as u8);
        data.extend(label.as_str().bytes());
        match self.ask(PREPARE, &data, &mut [0; Volume::LENGTH])? {
            (PREPARING, ..) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    /// Spazio libero in questa posizione, dall'inizio del disco. Il rifiuto è [`Refusal::Table`] se il disco non ha una
    /// tabella GPT intatta: allora si può solo preparare da capo.
    pub fn free_area(&self, disk: &Disk, index: u32) -> Result<Option<Area>, Error> {
        let mut data = [0; 20];
        data[..16].copy_from_slice(&disk.key());
        data[16..].copy_from_slice(&index.to_le_bytes());
        let mut answer = [0; Volume::LENGTH];
        match self.ask(LIST_FREE, &data, &mut answer)? {
            (FREE_AREA, length, _) => {
                let area = Area::decode(&answer[..length]);
                area.map(Some).ok_or(Error::Unavailable)
            }
            (END, ..) => Ok(None),
            _ => Err(Error::Unavailable),
        }
    }

    /// Crea un volume vuoto in uno spazio libero, o in una sua parte. Gli altri volumi non cambiano, ma devono essere
    /// chiusi. Rifiuti e conclusione sono quelli di [`Self::prepare`]: se il disco torna senza il volume nuovo, non è
    /// riuscito.
    pub fn create_volume(
        &self,
        disk: &Disk,
        area: &Area,
        format: Format,
        label: &Label,
    ) -> Result<(), Error> {
        let mut data = [disk.key(), area.encode()].concat();
        data.push(format as u8);
        data.extend(label.as_str().bytes());
        match self.ask(CREATE, &data, &mut [0; Volume::LENGTH])? {
            (PREPARING, ..) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    /// **Elimina un volume e i suoi file**, lasciando libero il suo spazio. Va chiamato dopo aver mostrato all'utente
    /// quale volume e che cosa contiene, e averne avuto la conferma. Il rifiuto è [`Refusal::Missing`] se intanto il disco
    /// è cambiato e [`Refusal::Busy`] se un volume del disco è in uso.
    pub fn delete_volume(&self, volume: &Volume) -> Result<(), Error> {
        match self.ask(DELETE, &key(volume), &mut [0; Volume::LENGTH])? {
            (DELETED, ..) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    /// Lunghezza massima, in settori, a cui si può portare un volume ext4: uguale a quella attuale se dopo non c'è spazio
    /// libero. Il rifiuto è [`Refusal::Unsupported`] se il volume non è di Linux e [`Refusal::Table`] se il disco non ha
    /// una tabella GPT intatta.
    pub fn room(&self, volume: &Volume) -> Result<u64, Error> {
        let mut answer = [0; Volume::LENGTH];
        match self.ask(ROOM, &key(volume), &mut answer)? {
            (FREE_AREA, length, _) => {
                let area = Area::decode(&answer[..length]);
                area.map(|area| area.sectors).ok_or(Error::Unavailable)
            }
            _ => Err(Error::Unavailable),
        }
    }

    /// Allunga la partizione di un volume ext4 fino a `sectors` settori, un multiplo di 1 MiB non oltre [`Self::room`]. Poi
    /// spetta a chi chiama ingrandire il filesystem, che ha preso con [`Self::repair`]: il volume ha lo stesso
    /// identificatore e un altro collegamento.
    ///
    /// Il rifiuto è [`Refusal::Request`] se la lunghezza è errata o il collegamento non lo permette, come per
    /// [`Self::repair`], e [`Refusal::Busy`] se un volume del disco è in uso.
    pub fn extend(&self, volume: &Volume, sectors: u64) -> Result<(), Error> {
        let mut data = [0; 28];
        data[..20].copy_from_slice(&key(volume));
        data[20..].copy_from_slice(&sectors.to_le_bytes());
        match self.ask(EXTEND, &data, &mut [0; Volume::LENGTH])? {
            (EXTENDED, ..) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    /// Prende un volume ext4 per ripararlo, senza passare da un filesystem. **Chi lo riceve può cambiare qualunque suo
    /// file**: spetta a lui chiedere le conferme all'utente.
    ///
    /// Il rifiuto è [`Refusal::Request`] se il collegamento non lo permette, [`Refusal::Missing`] se intanto il disco è
    /// cambiato, [`Refusal::Busy`] se qualcuno usa il volume e [`Refusal::Unsupported`] se non è di Linux.
    pub fn repair(&self, volume: &Volume) -> Result<Repair, Error> {
        let (kind, _, handles) = self.exchange(REPAIR, &key(volume), &mut [0; Volume::LENGTH])?;
        match (kind, handles) {
            (REPAIRING, [Some(partition), Some(end), ..]) => Ok(Repair {
                partition: Channel(partition),
                end: Channel(end),
            }),
            _ => Err(Error::Unavailable),
        }
    }

    /// Un altro collegamento, da consegnare a un programma fidato. Non permette [`Self::repair`].
    pub fn share(&self) -> Result<Self, Error> {
        self.channel(SHARE, &[]).map(Self)
    }

    /// Come [`Self::share`], ma permette anche [`Self::repair`]. Va dato soltanto al programma che ripara. Il rifiuto è
    /// [`Refusal::Request`] se non lo permette nemmeno questo.
    pub fn share_repair(&self) -> Result<Self, Error> {
        self.channel(SHARE_REPAIR, &[]).map(Self)
    }

    fn channel(&self, kind: u32, data: &[u8]) -> Result<Channel, Error> {
        match self.ask(kind, data, &mut [0; Volume::LENGTH])? {
            (OPENED, _, Some(channel)) => Ok(Channel(channel)),
            _ => Err(Error::Unavailable),
        }
    }

    /// Restituisce tipo, lunghezza e handle della risposta.
    fn ask(
        &self,
        kind: u32,
        data: &[u8],
        answer: &mut [u8],
    ) -> Result<(u32, usize, Option<Handle>), Error> {
        let (kind, length, [handle, ..]) = self.exchange(kind, data, answer)?;
        Ok((kind, length, handle))
    }

    fn exchange(
        &self,
        kind: u32,
        data: &[u8],
        answer: &mut [u8],
    ) -> Result<(u32, usize, [Option<Handle>; MAX_HANDLES]), Error> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        let sent = self.0.send(&mut message, TIMEOUT);
        sent.map_err(|_| Error::Unavailable)?;
        let received = self.0.receive(answer, TIMEOUT);
        let received = received.map_err(|_| Error::Unavailable)?;
        if received.protocol != PROTOCOL {
            return Err(Error::Unavailable);
        }
        if received.kind == REFUSED {
            let reason = answer.first().copied().and_then(Refusal::from_byte);
            let reason = reason.filter(|_| received.length == 1);
            return Err(reason.map_or(Error::Unavailable, Error::Refused));
        }
        Ok((received.kind, received.length, received.handles))
    }
}

/// Riconosce un volume e il suo collegamento.
fn key(volume: &Volume) -> [u8; 20] {
    let mut data = [0; 20];
    data[..16].copy_from_slice(&volume.id);
    data[16..].copy_from_slice(&volume.connection.to_le_bytes());
    data
}
