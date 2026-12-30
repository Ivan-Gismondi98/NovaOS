//! Ciò che resta dei client se il servizio si interrompe, in una memoria che gli sopravvive.
//!
//! ```text
//! modifiche in corso | elementi rimossi ma ancora in uso | client 0 | client 1 | …
//! ```
//!
//! La scrive il servizio mentre lavora, e la legge quello che lo sostituisce: vedere [`Server::restore`].

use alloc::vec;
use alloc::vec::Vec;

use nova_file_protocol::Access;
use nova_vfs::Node;

use crate::{ASSURED, Client, Memory, OpenFile, Server};

const HEAD: usize = 4096;
/// Elementi rimossi che trovano posto nella prima pagina.
const MAX_REMOVED: usize = (HEAD - 8) / 8;
/// Al posto del numero, se sono di più.
const TOO_MANY: u16 = u16::MAX;

/// Byte di un file aperto: elemento e caratteristiche.
const FILE: usize = 16;
/// Byte di un client: momento, diritti, se ha altri file oltre a questi, e cartella, poi i suoi primi [`ASSURED`] file.
const CLIENT: usize = 16 + ASSURED * FILE;

const USED: u8 = 1;
const READ: u8 = 1 << 1;
const WRITE: u8 = 1 << 2;
const APPEND: u8 = 1 << 3;
const NEW: u8 = 1 << 4;
const LOCKED: u8 = 1 << 5;
const LOST: u8 = 1 << 6;

/// A che punto è la conversazione con un client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Posto libero.
    Free = 0,
    /// Nessuna richiesta in corso.
    Idle = 1,
    /// Attende una risposta.
    Busy = 2,
    /// La risposta sta partendo: non si sa se l'ha ricevuta.
    Answering = 3,
}

/// Byte della memoria per questo numero di client, in pagine intere.
#[must_use]
pub const fn length(clients: usize) -> usize {
    (HEAD + clients * CLIENT).next_multiple_of(4096)
}

/// La memoria, che deve essere lunga almeno [`length`] e contenere zeri all'inizio.
pub struct Board<M>(M);

impl<M: Memory> Board<M> {
    /// `None` se la memoria non basta per `clients`.
    pub fn new(memory: M, clients: usize) -> Option<Self> {
        (memory.is_writable() && memory.length() >= length(clients)).then_some(Self(memory))
    }

    pub fn set_stage(&self, place: usize, stage: Stage) {
        self.0.write(position(place), &[stage as u8]);
    }

    #[must_use]
    pub fn stage(&self, place: usize) -> Stage {
        let mut stage = [0];
        self.0.read(position(place), &mut stage);
        match stage[0] {
            1 => Stage::Idle,
            2 => Stage::Busy,
            3 => Stage::Answering,
            _ => Stage::Free,
        }
    }

    /// Prima di una richiesta che può modificare il filesystem.
    pub fn begin_change(&self) {
        self.0.write(0, &[1]);
    }

    /// Dopo una richiesta che può averlo modificato, o dopo un `sync`.
    pub fn save_server<F>(&self, server: &Server<F>) {
        let mut head = [0; HEAD];
        let removed = server.uses.iter().filter(|(_, usage)| usage.removed);
        let mut count = 0;
        for (node, _) in removed {
            if let Some(place) = head.get_mut(8 + count * 8..16 + count * 8) {
                place.copy_from_slice(&node.0.to_le_bytes());
            }
            count += 1;
        }
        let number = if count > MAX_REMOVED {
            TOO_MANY
        } else {
            count as u16
        };
        head[2..4].copy_from_slice(&number.to_le_bytes());
        let end = 8 + count.min(MAX_REMOVED) * 8;
        self.0.write(2, &head[2..end]);
        // Per ultimo: finché vale uno si scarta di più.
        self.0.write(0, &[(server.changed || server.failed).into()]);
    }

    /// Dopo una richiesta che ha aperto, chiuso o bloccato file, e dopo un `sync`. Non cambia il momento.
    pub fn save_client<F>(&self, place: usize, client: &Client, server: &Server<F>) {
        let mut data = vec![0; CLIENT];
        data[1] = client.access.to_byte();
        // Chi ne ha di più non si ritrova: un numero dimenticato potrebbe passare a un altro file.
        let others = client.files.iter().skip(ASSURED);
        data[2] = others.flatten().next().is_some().into();
        data[8..16].copy_from_slice(&client.root.0.to_le_bytes());
        let places = data[16..].as_chunks_mut::<FILE>().0;
        for (place, file) in places.iter_mut().zip(&client.files) {
            let Some(file) = file else {
                continue;
            };
            place[..8].copy_from_slice(&file.node.0.to_le_bytes());
            let is_locked = server.locks.is_used(file.node, client.id);
            let flags = [
                (true, USED),
                (file.access.read, READ),
                (file.access.write, WRITE),
                (file.append, APPEND),
                (server.new.contains(&file.node), NEW),
                (is_locked, LOCKED),
                (file.is_lost, LOST),
            ];
            let flags = flags.into_iter().filter(|(is_set, _)| *is_set);
            place[8] = flags.fold(0, |all, (_, flag)| all | flag);
        }
        self.0.write(position(place) + 1, &data[1..]);
    }

    /// Ciò che va considerato perduto. Da leggere prima di ogni altra scrittura.
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut head = vec![0; HEAD];
        self.0.read(0, &mut head);
        let count = u16::from_le_bytes([head[2], head[3]]);
        let places = head[8..].as_chunks::<8>().0;
        let removed = places.iter().take(count.into());
        Losses {
            is_changed: head[0] != 0,
            is_all_removed: count > MAX_REMOVED as u16,
            removed: removed
                .map(|node| Node(u64::from_le_bytes(*node)))
                .collect(),
        }
    }

    pub(crate) fn client(&self, place: usize) -> Option<Saved> {
        let mut data = vec![0; CLIENT];
        self.0.read(position(place), &mut data);
        if data[2] != 0 {
            return None;
        }
        let node = |data: &[u8]| {
            let number = data.first_chunk().copied().unwrap_or_default();
            Node(u64::from_le_bytes(number))
        };
        let files = data[16..].as_chunks::<FILE>().0.iter().map(|file| {
            let has = |flag| file[8] & flag != 0;
            has(USED).then(|| {
                let file = OpenFile {
                    node: node(file),
                    access: Access {
                        read: has(READ),
                        write: has(WRITE),
                    },
                    append: has(APPEND),
                    is_lost: has(LOST),
                };
                File {
                    file,
                    is_new: has(NEW),
                    is_locked: has(LOCKED),
                }
            })
        });
        Some(Saved {
            access: Access::from_byte(data[1])?,
            root: node(&data[8..]),
            files: files.collect(),
        })
    }
}

fn position(place: usize) -> usize {
    HEAD + place * CLIENT
}

/// Che cosa può mancare dopo un'interruzione.
pub struct Losses {
    /// C'erano modifiche non ancora permanenti.
    pub(crate) is_changed: bool,
    is_all_removed: bool,
    removed: Vec<Node>,
}

impl Losses {
    /// Vero se l'elemento era già tolto dalla sua cartella: il suo numero può passare a un altro.
    pub(crate) fn is_removed(&self, node: Node) -> bool {
        self.is_all_removed || self.removed.contains(&node)
    }
}

/// Un client com'era.
pub(crate) struct Saved {
    pub(crate) access: Access,
    pub(crate) root: Node,
    pub(crate) files: Vec<Option<File>>,
}

pub(crate) struct File {
    pub(crate) file: OpenFile,
    /// Poteva non essere ancora sul disco.
    pub(crate) is_new: bool,
    /// Il client ne aveva bloccato una parte.
    pub(crate) is_locked: bool,
}
