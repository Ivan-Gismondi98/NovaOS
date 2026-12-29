//! Dischi esterni: collega al loro gestore, separato da quello dei volumi del sistema, i driver USB e i dischi arrivati
//! a computer acceso.
//!
//! Un disco preparato da altri può essere difettoso o molto lento. Il sistema non attende mai questo gestore, e se si
//! interrompe continua a funzionare.

use alloc::vec::Vec;
use core::time::Duration;

use nova_block::{Description, MAX_LENGTH, PROTOCOL as DISK, Part, Request, removable, reply};
use nova_rt::ipc::{Channel, Handle, Message, Received};
use nova_rt::process::Priority;
use nova_startup::{Child, Resources, watch};
use nova_supervision::Failures;
use nova_volumes::{
    ADD_CLIENT, ADD_EXTERNAL_DISK, ADD_SOURCE, CARD_CLOSED, CLOSE_CARD, DISK_LOST, DISK_READY,
    PROTOCOL, SET_PROGRAM, SOURCE_LOST, Volume,
};

use crate::Problem;
use crate::devices::{CardDisk, Devices};

/// Pagine del gestore, comprese quelle dei servizi dei file: bastano per due volumi in uso.
pub(crate) const PAGES: u64 = 6600;
const STACK_PAGES: u32 = 64;
/// Per rendere permanenti le modifiche a un disco, se una copia di sicurezza era in corso.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(15);
/// Attesa prima di cercare di nuovo i driver che mancano.
const RETRY: Duration = Duration::from_secs(1);
/// Un driver appena pronto risponde subito.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(1);
/// Tempo in cui il gestore, appena partito, trova i dischi già collegati.
const DISCOVERY: Duration = Duration::from_secs(5);

/// Un disco è comparso o è stato tolto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// `is_readable` è falso se non contiene partizioni che il sistema sa riconoscere. `is_new` è falso se c'era
    /// già quando il gestore è partito.
    Connected {
        is_readable: bool,
        is_new: bool,
    },
    Removed,
    /// Nessuno usa più i dischi di questa scheda.
    Closed(u32),
}

pub(crate) struct External {
    /// Assente se il computer non può avere controller USB, o dopo un'interruzione.
    manager: Option<Child>,
    /// Un controller può arrivare a computer acceso: una sessione già aperta deve poterne usare i dischi.
    is_expected: bool,
    /// Driver collegati al gestore.
    sources: u8,
    /// Dischi arrivati a computer acceso, non tramite USB: da ognuno si ottiene un canale per il gestore, anche quando
    /// riparte.
    disks: Vec<CardDisk>,
    /// Dischi che il gestore ha trovato e che sono ancora collegati.
    connected: u32,
    /// Schede di cui il gestore sta chiudendo i dischi.
    closing: Vec<u32>,
    /// Quando cercare quelli che mancano.
    next_search: Duration,
    /// Quando riavviare il gestore. Assente dopo troppe interruzioni.
    restart: Option<Duration>,
    started: Duration,
    failures: Failures,
}

impl External {
    pub(crate) fn new(is_expected: bool) -> Self {
        Self {
            manager: None,
            is_expected,
            sources: 0,
            disks: Vec::new(),
            connected: 0,
            closing: Vec::new(),
            next_search: Duration::ZERO,
            restart: Some(Duration::ZERO),
            started: Duration::ZERO,
            failures: Failures::default(),
        }
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.manager.iter().flat_map(Child::handles)
    }

    /// Quando chiamare di nuovo [`Self::check`], anche se non succede altro.
    pub(crate) fn deadline(&self, devices: &Devices) -> Option<Duration> {
        let count = devices.usb_controllers();
        match self.manager {
            None if count > 0 || self.is_expected => self.restart,
            Some(_) if self.sources < count => Some(self.next_search),
            _ => None,
        }
    }

    /// Avvia o riavvia ciò che manca, senza attendere. Restituisce un cambiamento alla volta. Un errore riguarda gli
    /// altri componenti.
    pub(crate) fn check(
        &mut self,
        resources: &Resources,
        devices: &Devices,
    ) -> Result<Option<Change>, Problem> {
        let now = nova_rt::now();
        self.add_disks(devices, devices.take_new_disks());
        if self
            .deadline(devices)
            .is_some_and(|deadline| now >= deadline)
        {
            if self.manager.is_none() {
                self.start(resources, devices);
            }
            self.next_search = now + RETRY;
            self.connect(devices)?;
        }
        let Some(manager) = &self.manager else {
            // Con il gestore si sono chiusi anche i dischi.
            return Ok(self.closing.pop().map(Change::Closed));
        };
        let mut data = [0; Volume::LENGTH];
        loop {
            match manager.news(&mut data) {
                Ok(Some(received)) => match received.kind {
                    DISK_READY => {
                        self.connected += 1;
                        // Il numero del disco, poi quello delle partizioni.
                        return Ok(Some(Change::Connected {
                            is_readable: data[4..8] != [0; 4],
                            is_new: now.saturating_sub(self.started) > DISCOVERY,
                        }));
                    }
                    DISK_LOST => {
                        self.connected = self.connected.saturating_sub(1);
                        return Ok(Some(Change::Removed));
                    }
                    CARD_CLOSED => {
                        let card = data.first_chunk().copied().map(u32::from_le_bytes);
                        let index = self.closing.iter().position(|other| Some(*other) == card);
                        if let Some(index) = index {
                            return Ok(Some(Change::Closed(self.closing.remove(index))));
                        }
                    }
                    SOURCE_LOST => self.sources = self.sources.saturating_sub(1),
                    // Un rifiuto: il gestore non ha accettato un driver o una sessione.
                    kind => {
                        log!("Gestore dei dischi esterni: risposta {kind}");
                    }
                },
                Ok(None) => return Ok(None),
                Err(error) => {
                    self.stop(&error);
                    return Ok(self.closing.pop().map(Change::Closed));
                }
            }
        }
    }

    /// Vero se è collegato un disco che una sospensione interromperebbe come se venisse tolto.
    pub(crate) fn has_disks(&self) -> bool {
        self.connected > 0
    }

    /// Smette di usare i dischi di una scheda. Alla fine arriva [`Change::Closed`].
    pub(crate) fn close(&mut self, card: u32) {
        self.disks.retain(|disk| disk.card != card);
        self.closing.push(card);
        if let Some(manager) = &self.manager
            && let Err(error) = manager.send(CLOSE_CARD, &card.to_le_bytes(), None)
        {
            self.stop(&error);
        }
    }

    /// La scheda si ferma senza attendere la chiusura.
    pub(crate) fn abandon(&mut self, card: u32) {
        self.closing.retain(|other| *other != card);
    }

    /// Canale con cui una sessione usa i dischi esterni. Assente se il computer non può averne.
    pub(crate) fn open(&mut self) -> Result<Option<Channel>, Problem> {
        let Some(manager) = &self.manager else {
            return Ok(None);
        };
        let [near, far] = Channel::pair()?;
        if let Err(error) = manager.send(ADD_CLIENT, &[], Some(far.0)) {
            self.stop(&error);
            return Ok(None);
        }
        Ok(Some(near))
    }

    fn start(&mut self, resources: &Resources, devices: &Devices) {
        let started = resources.program("volumi").and_then(|program| {
            let manager = Child::start(
                "gestore dei dischi esterni",
                program,
                (PAGES, STACK_PAGES),
                Priority::Inherited,
                PROTOCOL,
                CLOSE_TIMEOUT,
            )?;
            // Due argomenti che il servizio dei file non usa.
            manager.send(SET_PROGRAM, &[0; 16], Some(resources.share("file")?))?;
            Ok(manager)
        });
        (self.sources, self.connected, self.started) = (0, 0, nova_rt::now());
        match started {
            Ok(manager) => self.manager = Some(manager),
            Err(error) => self.stop(&error),
        }
        let disks = core::mem::take(&mut self.disks);
        self.add_disks(devices, disks);
    }

    /// Consegna i dischi al gestore, se c'è, e li conserva. Dimentica quelli tolti o che non rispondono: una risposta in
    /// ritardo sembrerebbe quella della richiesta successiva.
    fn add_disks(&mut self, devices: &Devices, disks: Vec<CardDisk>) {
        for disk in disks {
            // L'autorizzazione può essere stata tolta mentre il driver partiva.
            if !devices.cards.is_usable(disk.card) {
                continue;
            }
            let Some(copy) = share(&disk.channel) else {
                log!("Un disco esterno non risponde");
                continue;
            };
            let card = disk.card.to_le_bytes();
            self.disks.push(disk);
            let Some(manager) = &self.manager else {
                continue;
            };
            if let Err(error) = manager.send(ADD_EXTERNAL_DISK, &card, Some(copy)) {
                self.stop(&error);
            }
        }
    }

    /// Il gestore non è più utilizzabile: riparte dopo una pausa, sempre più lunga.
    fn stop(&mut self, error: &nova_startup::Error) {
        self.manager = None;
        let now = nova_rt::now();
        let delay = self.failures.record(now.saturating_sub(self.started));
        self.restart = delay.map(|delay| now + delay);
        log!("Gestore dei dischi esterni interrotto: {error:?}, riavvio tra {delay:?}");
    }

    /// Consegna al gestore i driver USB pronti che non ha ancora.
    fn connect(&mut self, devices: &Devices) -> Result<(), Problem> {
        for index in 0..devices.usb_controllers() {
            let Some(CardDisk {
                card,
                channel: driver,
            }) = devices.connect_usb_card(index)?
            else {
                break;
            };
            if !devices.cards.is_usable(card) {
                continue;
            }
            // Un driver già collegato risponde che un altro riceve gli avvisi.
            let Some(event) = watch(&driver, removable::PROTOCOL) else {
                continue;
            };
            let mut message = Message {
                protocol: PROTOCOL,
                kind: ADD_SOURCE,
                data: &card.to_le_bytes(),
                handles: [Some(driver.0), Some(event.0), None, None],
            };
            let Some(manager) = &self.manager else {
                break;
            };
            match manager.send_all(&mut message) {
                Ok(()) => self.sources += 1,
                Err(error) => {
                    self.stop(&error);
                    break;
                }
            }
        }
        Ok(())
    }
}

/// Altro canale verso un disco intero. Non attende a lungo: qui un disco lento fermerebbe tutto il sistema.
fn share(disk: &Channel) -> Option<Handle> {
    let mut answer = [0; Description::LENGTH];
    let received = ask(disk, Request::Describe, &mut answer)?;
    let description = Description::decode(&answer[..received.length])?;
    let whole = Part {
        first: 0,
        sectors: description.sectors,
    };
    let received = ask(disk, Request::Share(whole), &mut answer)?;
    let [copy, ..] = received.handles;
    copy.filter(|_| received.kind == reply::SHARED)
}

fn ask(disk: &Channel, request: Request, answer: &mut [u8]) -> Option<Received> {
    let mut buffer = [0; MAX_LENGTH];
    let (kind, length) = request.encode(&mut buffer);
    let mut message = Message {
        protocol: DISK,
        kind,
        data: &buffer[..length],
        ..Message::default()
    };
    disk.send(&mut message, Some(ANSWER_TIMEOUT)).ok()?;
    disk.receive(answer, Some(ANSWER_TIMEOUT)).ok()
}
