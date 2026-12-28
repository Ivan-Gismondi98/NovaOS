//! Traffico affidato alla VPN. I pacchetti da cifrare passano al servizio della VPN, e quelli decifrati tornano da lì.
//!
//! La VPN in uso è scritta anche in un file, senza chiavi: se il servizio di rete riparte, il traffico resta fermo
//! finché il servizio della VPN non torna o l'utente non si scollega. Il file vale fino allo spegnimento: lo
//! elimina `nova-system` all'avvio.

use alloc::vec;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};

use nova_net_protocol::Refusal;
use nova_net_protocol::message::{MAX_MESSAGE, MessageReceiver, MessageSender};
use nova_net_protocol::stream::{self, Broken, Direction, Wish};
use nova_net_protocol::tunnel::{FILE, List, Part, Start};
use nova_net_stack::{Stack, Tunnel as Route};
use nova_program::files::{Error as FilesError, FileError, Folder, Kind, Refusal as FileRefusal};
use nova_rt::ipc::{Channel, Event, Handle};
use nova_service::Resources;

use crate::connection::{Connection, Side};

const TRANSFER: usize = 4 << 10;
/// Byte di un elenco con un solo elemento.
const ENTRY: usize = 18;
const MAX_FILE: usize = Start::LENGTH + 3 * List::MAX_TOTAL * ENTRY;
/// Pacchetti trasferiti in un colpo solo: il resto del lavoro non deve attendere.
const BATCH: usize = 64;
/// I pacchetti contengono già il proprio indirizzo.
const NOBODY: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

pub(crate) struct Tunnel {
    /// Senza la cartella il blocco non sopravvivrebbe a un'interruzione, quindi la VPN non parte.
    folder: Option<Folder>,
    /// Elenchi ricevuti per la prossima VPN.
    draft: Vec<List>,
    /// Vero se il traffico è affidato alla VPN.
    pub(crate) is_active: bool,
    link: Option<Link>,
}

/// Memoria condivisa con il servizio della VPN.
struct Link {
    side: Side,
    /// Pacchetti già decifrati.
    arrived: MessageReceiver,
    /// Pacchetti da cifrare.
    leaving: MessageSender,
}

impl Tunnel {
    /// Se il servizio si era interrotto mentre la VPN era in uso, il blocco riprende da subito.
    pub(crate) fn open(folder: Option<Handle>, stack: &mut Stack) -> Self {
        let folder = folder.and_then(|folder| Folder::new(Channel(folder), TRANSFER).ok());
        let mut tunnel = Self {
            folder,
            draft: Vec::new(),
            is_active: false,
            link: None,
        };
        match tunnel.load() {
            Ok(None) => {}
            Ok(Some(content)) => {
                let route = read(&content);
                let is_restored = route.is_some_and(|route| stack.set_tunnel(Some(&route)).is_ok());
                if !is_restored {
                    stack.block();
                }
                tunnel.is_active = true;
                let _ = nova_rt::log("VPN interrotta: il traffico resta fermo");
            }
            Err(_) => {
                stack.block();
                tunnel.is_active = true;
                let _ = nova_rt::log("Stato della VPN non leggibile: il traffico resta fermo");
            }
        }
        tunnel
    }

    fn load(&mut self) -> Result<Option<Vec<u8>>, FilesError> {
        let Some(folder) = &mut self.folder else {
            return Ok(None);
        };
        let mut content = vec![0; MAX_FILE + 1];
        let length = folder.read_whole(FILE.as_bytes(), &mut content)?;
        Ok(length.map(|length| {
            content.truncate(length);
            content
        }))
    }

    pub(crate) fn add(&mut self, list: List) -> Result<(), Refusal> {
        let same = self.draft.iter().filter(|other| other.part == list.part);
        let count: usize = same.map(|other| other.entries().len()).sum();
        if count + list.entries().len() > List::MAX_TOTAL {
            return Err(Refusal::Full);
        }
        self.draft.push(list);
        Ok(())
    }

    /// Affida il traffico alla VPN. Dopo un errore resta tutto com'era.
    pub(crate) fn start(
        &mut self,
        start: Start,
        stack: &mut Stack,
        wake: &Event,
    ) -> Result<Resources, Refusal> {
        let draft = core::mem::take(&mut self.draft);
        let folder = self.folder.as_mut().ok_or(Refusal::Denied)?;
        let route = route(start, &draft);
        let (side, handles) = Connection::share(wake).map_err(|_| Refusal::Full)?;
        // Prima di cambiare qualcosa: una VPN errata non deve lasciare il blocco.
        if !route.is_valid() {
            return Err(Refusal::Address);
        }
        folder
            .replace(FILE.as_bytes(), b"nuovo", &write(start, &draft))
            .map_err(|_| Refusal::Full)?;
        if stack.set_tunnel(Some(&route)).is_err() {
            stack.block();
        }
        self.is_active = true;
        self.link = Some(Link {
            side,
            arrived: MessageReceiver::new(Direction::Outgoing),
            leaving: MessageSender::new(Direction::Incoming),
        });
        Ok(handles)
    }

    /// Il traffico torna a usare la rete.
    pub(crate) fn stop(&mut self, stack: &mut Stack) -> Result<(), Refusal> {
        self.link = None;
        self.draft.clear();
        if !self.is_active {
            return Ok(());
        }
        if let Some(folder) = &mut self.folder {
            match folder.remove(Kind::File, FILE.as_bytes()) {
                Ok(()) | Err(FilesError::Refused(FileRefusal::File(FileError::NotFound))) => {}
                Err(_) => return Err(Refusal::Full),
            }
        }
        // Senza una VPN non c'è nulla che possa essere sbagliato.
        let _ = stack.set_tunnel(None);
        self.is_active = false;
        Ok(())
    }

    /// Il servizio della VPN non c'è più. Il blocco resta.
    pub(crate) fn abandon(&mut self) {
        self.link = None;
        self.draft.clear();
    }

    /// Trasferisce i pacchetti pronti.
    pub(crate) fn work(&mut self, stack: &mut Stack) {
        let is_open = match &mut self.link {
            Some(link) => link.transfer(stack).unwrap_or(false),
            None => false,
        };
        if !is_open {
            self.link = None;
            // Nessuno li cifrerà: chi li ha inviati li ripete.
            while stack.next_for_tunnel().is_some() {}
        }
    }

    /// Vero se ci sono pacchetti e posto per trasferirli.
    pub(crate) fn has_work(&self, stack: &Stack) -> bool {
        self.link.as_ref().is_some_and(|link| {
            let memory = &link.side.memory;
            let has_arrived = link.arrived.peek(memory, &mut [0; MAX_MESSAGE]);
            !matches!(has_arrived, Ok(None))
                || stack.has_for_tunnel() && link.leaving.has_room(memory) == Ok(true)
        })
    }
}

impl Link {
    /// Falso se il servizio della VPN l'ha lasciata.
    fn transfer(&mut self, stack: &mut Stack) -> Result<bool, Broken> {
        let memory = &self.side.memory;
        if stream::wish(memory)? == Wish::Close {
            return Ok(false);
        }
        let mut packet = [0; MAX_MESSAGE];
        for _ in 0..BATCH {
            let Some((length, _)) = self.arrived.peek(memory, &mut packet)? else {
                break;
            };
            stack.receive_from_tunnel(&packet[..length]);
            self.arrived.advance(memory, length);
        }
        while self.leaving.has_room(memory)?
            && let Some(packet) = stack.next_for_tunnel()
        {
            self.leaving.push(memory, &packet, NOBODY)?;
        }
        if self.arrived.take_signal() | self.leaving.take_signal() {
            self.side.signal();
        }
        Ok(true)
    }
}

fn route(start: Start, lists: &[List]) -> Route {
    let entries = |part| {
        let lists = lists.iter().filter(move |list| list.part == part);
        lists.flat_map(|list| list.entries().iter().copied())
    };
    let addresses = |part| entries(part).map(|(address, _)| address).collect();
    Route {
        addresses: addresses(Part::Address),
        networks: entries(Part::Network).collect(),
        name_servers: addresses(Part::NameServer),
        mtu: start.mtu,
        port: start.port,
        server: start.server,
        is_exclusive: start.is_exclusive,
    }
}

/// Contenuto del file: [`Start`], poi ogni elemento degli elenchi.
fn write(start: Start, lists: &[List]) -> Vec<u8> {
    let mut content = Vec::from(start.encode());
    for list in lists {
        for entry in list.entries() {
            let mut data = [0; List::MAX_LENGTH];
            let length = List::new(list.part, &[*entry]).encode(&mut data);
            content.extend_from_slice(&data[..length]);
        }
    }
    content
}

/// `None` se il file è alterato.
fn read(content: &[u8]) -> Option<Route> {
    let (start, entries) = content.split_at_checked(Start::LENGTH)?;
    let (entries, []) = entries.as_chunks::<ENTRY>() else {
        return None;
    };
    let lists: Option<Vec<_>> = entries.iter().map(|entry| List::decode(entry)).collect();
    Some(route(Start::decode(start)?, &lists?))
}
