//! Blocchi sui file, con cui programmi diversi si coordinano. Sono avvisi: letture e scritture non li controllano.

use alloc::vec::Vec;
use core::ops::Range;

use nova_file_protocol::{Error, Lock};
use nova_vfs::Node;

/// Parti bloccate insieme da un client.
pub const MAX_LOCKS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Owner {
    pub(crate) client: u64,
    /// Numero del file aperto, per i blocchi che non valgono per tutto il client.
    pub(crate) file: Option<u32>,
}

struct Held {
    node: Node,
    owner: Owner,
    range: Range<u64>,
    is_exclusive: bool,
}

#[derive(Default)]
pub(crate) struct Locks(Vec<Held>);

impl Locks {
    /// Errore se un altro ha già bloccato qualcosa di incompatibile.
    pub(crate) fn check(
        &self,
        node: Node,
        owner: Owner,
        lock: Lock,
        range: &Range<u64>,
    ) -> Result<(), Error> {
        let is_blocked = self.0.iter().any(|held| {
            held.node == node
                && held.owner != owner
                // I due tipi di blocco non si vedono tra loro, come su Linux.
                && held.owner.file.is_some() == owner.file.is_some()
                && held.range.start < range.end
                && range.start < held.range.end
                && match lock {
                    Lock::Free => false,
                    Lock::Shared => held.is_exclusive,
                    Lock::Exclusive => true,
                }
        });
        if is_blocked { Err(Error::Busy) } else { Ok(()) }
    }

    /// Dà a `range` lo stato `lock`, qualunque avesse prima per lo stesso proprietario.
    pub(crate) fn set(
        &mut self,
        node: Node,
        owner: Owner,
        lock: Lock,
        range: Range<u64>,
    ) -> Result<(), Error> {
        self.check(node, owner, lock, &range)?;
        let is_exclusive = lock == Lock::Exclusive;
        let mut parts = Vec::new();
        let mut whole = range.clone();
        for held in &self.0 {
            if held.node != node || held.owner != owner {
                continue;
            }
            let (start, end) = (held.range.start, held.range.end);
            if lock != Lock::Free
                && held.is_exclusive == is_exclusive
                && start <= whole.end
                && whole.start <= end
            {
                // Uguale e vicino: diventa un blocco solo.
                whole = whole.start.min(start)..whole.end.max(end);
                continue;
            }
            for part in [start..end.min(range.start), start.max(range.end)..end] {
                if part.start < part.end {
                    parts.push((part, held.is_exclusive));
                }
            }
        }
        if lock != Lock::Free {
            parts.push((whole, is_exclusive));
        }
        let others = self.0.iter().filter(|held| {
            held.owner.client == owner.client && (held.node, held.owner) != (node, owner)
        });
        // Chi libera deve sempre riuscirci, anche se divide un blocco in due.
        if lock != Lock::Free && others.count() + parts.len() > MAX_LOCKS {
            return Err(Error::Limit);
        }
        self.0
            .retain(|held| held.node != node || held.owner != owner);
        self.0
            .extend(parts.into_iter().map(|(range, is_exclusive)| Held {
                node,
                owner,
                range,
                is_exclusive,
            }));
        Ok(())
    }

    /// Il client ha chiuso un file. `is_last` è vero se non ha altri usi di `node`.
    pub(crate) fn close(&mut self, node: Node, client: u64, file: u32, is_last: bool) {
        self.0.retain(|held| {
            let is_released = match held.owner.file {
                Some(number) => number == file,
                None => is_last,
            };
            held.node != node || held.owner.client != client || !is_released
        });
    }

    /// Vero se il client ha bloccato una parte dell'elemento.
    pub(crate) fn is_used(&self, node: Node, client: u64) -> bool {
        let mut locks = self.0.iter();
        locks.any(|held| held.node == node && held.owner.client == client)
    }

    pub(crate) fn disconnect(&mut self, client: u64) {
        self.0.retain(|held| held.owner.client != client);
    }
}
