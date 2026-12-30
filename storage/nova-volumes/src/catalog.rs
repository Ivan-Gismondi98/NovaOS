//! Volumi conosciuti e passaggi tra i loro stati.

use alloc::vec::Vec;
use core::time::Duration;

use nova_partition::{LINUX_DATA, NTFS_DATA, Partition, WINDOWS_DATA};
use nova_sealed_volume::Seal;
use nova_supervision::Failures;

use crate::{Id, MAX_VOLUMES, Refusal, State, Volume};

/// Situazione di un volume. `S` è il servizio che lo usa.
#[derive(Debug, PartialEq, Eq)]
pub enum Phase<S> {
    Idle,
    Active {
        service: S,
        since: Duration,
        /// Sta terminando, su richiesta o perché il disco è assente.
        closing: bool,
    },
    /// Interrotto: non riparte prima di questo istante.
    Paused(Duration),
    Failed,
    Unsupported,
}

#[derive(Debug)]
pub struct Entry<S> {
    pub disk: u32,
    pub number: u32,
    pub partition: Partition,
    pub phase: Phase<S>,
    /// Si può solo leggere.
    pub is_protected: bool,
    /// Impronte con cui il servizio dei file lo controlla.
    pub seal: Option<Seal>,
    /// Il disco c'è e la sua tabella contiene ancora la partizione.
    present: bool,
    /// Vedere [`Volume::connection`].
    connection: u32,
    failures: Failures,
}

/// Come è finito un servizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Ha reso permanenti tutte le modifiche.
    Cleanly,
    /// Il filesystem non si può usare.
    NotMounted,
    Interrupted,
    /// Come [`Self::Interrupted`], ma alcune modifiche possono non essere sul disco.
    ChangesLost,
}

#[derive(Debug)]
pub struct Catalog<S> {
    entries: Vec<Entry<S>>,
    /// Dischi collegati finora.
    connections: u32,
}

impl<S> Default for Catalog<S> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            connections: 0,
        }
    }
}

impl<S> Entry<S> {
    #[must_use]
    pub fn describe(&self) -> Volume {
        let state = match &self.phase {
            Phase::Active { closing: true, .. } => State::Closing,
            Phase::Active { .. } => State::Active,
            _ if !self.present => State::Missing,
            Phase::Idle => State::Idle,
            Phase::Paused(_) => State::Interrupted,
            Phase::Failed => State::Failed,
            Phase::Unsupported => State::Unsupported,
        };
        Volume {
            id: self.partition.id.0,
            kind: self.partition.kind.0,
            disk: self.disk,
            number: self.number,
            sectors: self.partition.sectors,
            state,
            connection: self.connection,
        }
    }

    /// Un servizio lo usa, o sta finendo.
    #[must_use]
    pub fn is_in_use(&self) -> bool {
        matches!(self.phase, Phase::Active { .. })
    }

    /// Il servizio da usare, oppure `None` se va avviato.
    pub fn usable(&self, now: Duration) -> Result<Option<&S>, Refusal> {
        match &self.phase {
            Phase::Active { closing: true, .. } => Err(Refusal::Busy),
            Phase::Active { service, .. } => Ok(Some(service)),
            _ if !self.present => Err(Refusal::Missing),
            Phase::Idle => Ok(None),
            Phase::Paused(until) if now >= *until => Ok(None),
            Phase::Paused(_) => Err(Refusal::Busy),
            Phase::Failed => Err(Refusal::Failed),
            Phase::Unsupported => Err(Refusal::Unsupported),
        }
    }

    pub fn start(&mut self, service: S, now: Duration) {
        self.phase = Phase::Active {
            service,
            since: now,
            closing: false,
        };
    }

    /// Il filesystem può essere stato riparato: gli errori precedenti non contano più.
    pub fn retry(&mut self) {
        if matches!(self.phase, Phase::Paused(_) | Phase::Failed) {
            self.phase = Phase::Idle;
            self.failures = Failures::default();
        }
    }

    /// Registra la fine del servizio, che restituisce insieme alla richiesta di chiusura.
    pub fn end(&mut self, how: Ended, now: Duration) -> Option<(S, bool)> {
        let Phase::Active {
            service,
            since,
            closing,
        } = core::mem::replace(&mut self.phase, Phase::Idle)
        else {
            return None;
        };
        self.phase = match how {
            // Se il disco è assente l'errore non riguarda il volume.
            _ if !self.present => Phase::Idle,
            Ended::NotMounted => Phase::Failed,
            _ if closing => Phase::Idle,
            _ => match self.failures.record(now.saturating_sub(since)) {
                Some(delay) => Phase::Paused(now + delay),
                None => Phase::Failed,
            },
        };
        Some((service, closing))
    }
}

impl<S> Catalog<S> {
    #[must_use]
    pub fn entries(&self) -> &[Entry<S>] {
        &self.entries
    }

    pub fn entries_mut(&mut self) -> &mut [Entry<S>] {
        &mut self.entries
    }

    /// Numero dell'ultimo collegamento: vedere [`Volume::connection`].
    #[must_use]
    pub fn connection(&self) -> u32 {
        self.connections
    }

    /// Volume con questo identificatore. Se più partizioni lo condividono è la prima conosciuta: le
    /// altre non si possono usare.
    pub fn find(&mut self, id: &Id) -> Option<&mut Entry<S>> {
        self.entries
            .iter_mut()
            .find(|entry| entry.partition.id.0 == *id)
    }

    /// Il disco non c'è più. I servizi che lo usano vanno fermati da chi chiama.
    pub fn remove_disk(&mut self, disk: u32) {
        for entry in self.entries.iter_mut().filter(|entry| entry.disk == disk) {
            entry.present = false;
        }
    }

    /// Aggiorna i volumi di un disco appena collegato. Restituisce il numero di partizioni aggiunte o
    /// ritrovate.
    ///
    /// Un volume già conosciuto e assente si riconosce dall'identificatore, anche su un altro disco.
    pub fn add_disk(
        &mut self,
        disk: u32,
        partitions: impl IntoIterator<Item = (u32, Partition)>,
    ) -> usize {
        self.remove_disk(disk);
        self.connections = self.connections.wrapping_add(1);
        let connection = self.connections;
        let mut count = 0;
        for (number, partition) in partitions {
            let known = self
                .entries
                .iter_mut()
                .find(|entry| entry.partition.id == partition.id);
            match known {
                Some(entry) if !entry.present => {
                    entry.disk = disk;
                    entry.number = number;
                    entry.partition = partition;
                    entry.present = true;
                    entry.connection = connection;
                    entry.failures = Failures::default();
                    if !matches!(entry.phase, Phase::Active { .. }) {
                        entry.phase = initial(&partition, false);
                    }
                }
                known => {
                    let is_duplicate = known.is_some();
                    if self.entries.len() == MAX_VOLUMES {
                        self.entries.retain(is_known);
                    }
                    if self.entries.len() == MAX_VOLUMES {
                        break;
                    }
                    self.entries.push(Entry {
                        disk,
                        number,
                        partition,
                        phase: initial(&partition, is_duplicate),
                        is_protected: false,
                        seal: None,
                        present: true,
                        connection,
                        failures: Failures::default(),
                    });
                }
            }
            count += 1;
        }
        // Un doppione assente non serve: se torna viene riconosciuto di nuovo.
        self.entries
            .retain(|entry| entry.present || !matches!(entry.phase, Phase::Unsupported));
        count
    }
}

fn is_known<S>(entry: &Entry<S>) -> bool {
    entry.present || matches!(entry.phase, Phase::Active { .. })
}

fn initial<S>(partition: &Partition, is_duplicate: bool) -> Phase<S> {
    let has_id = partition.id.0 != [0; 16];
    if matches!(partition.kind, LINUX_DATA | WINDOWS_DATA | NTFS_DATA) && has_id && !is_duplicate {
        Phase::Idle
    } else {
        Phase::Unsupported
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_partition::Guid;
    use nova_supervision::MAX_FAILURES;

    const NOW: Duration = Duration::from_secs(100);

    fn partition(id: u128) -> Partition {
        Partition {
            kind: LINUX_DATA,
            id: Guid::new(id),
            first: 2048,
            sectors: 1000,
        }
    }

    fn catalog(disks: &[(u32, &[u128])]) -> Catalog<u32> {
        let mut catalog = Catalog::default();
        for (disk, ids) in disks {
            add(&mut catalog, *disk, ids);
        }
        catalog
    }

    fn add(catalog: &mut Catalog<u32>, disk: u32, ids: &[u128]) -> usize {
        let partitions = ids.iter().map(|id| partition(*id));
        catalog.add_disk(disk, (0..).zip(partitions))
    }

    fn state(catalog: &mut Catalog<u32>, id: u128) -> Option<State> {
        let entry = catalog.find(&Guid::new(id).0)?;
        Some(entry.describe().state)
    }

    fn entry(catalog: &mut Catalog<u32>, id: u128) -> &mut Entry<u32> {
        catalog.find(&Guid::new(id).0).unwrap()
    }

    #[test]
    fn a_volume_starts_once_and_closes() {
        let mut catalog = catalog(&[(0, &[1, 2])]);
        let entry = entry(&mut catalog, 1);
        assert_eq!(entry.usable(NOW), Ok(None));
        entry.start(7, NOW);
        assert_eq!(entry.usable(NOW), Ok(Some(&7)));
        if let Phase::Active { closing, .. } = &mut entry.phase {
            *closing = true;
        }
        assert_eq!(entry.usable(NOW), Err(Refusal::Busy));
        assert_eq!(entry.end(Ended::Cleanly, NOW), Some((7, true)));
        assert_eq!(entry.end(Ended::Cleanly, NOW), None);
        assert_eq!(state(&mut catalog, 1), Some(State::Idle));
        assert_eq!(state(&mut catalog, 2), Some(State::Idle));
        assert_eq!(state(&mut catalog, 3), None);
    }

    #[test]
    fn repeated_interruptions_make_it_fail() {
        let mut catalog = catalog(&[(0, &[1])]);
        let entry = entry(&mut catalog, 1);
        let mut now = NOW;
        for _ in 1..MAX_FAILURES {
            entry.start(1, now);
            entry.end(Ended::Interrupted, now);
            assert_eq!(entry.usable(now), Err(Refusal::Busy));
            now += Duration::from_secs(1);
            assert_eq!(entry.usable(now), Ok(None));
        }
        entry.start(1, now);
        entry.end(Ended::Interrupted, now);
        assert_eq!(entry.usable(now + NOW), Err(Refusal::Failed));
        // Ricollegare il disco permette di riprovare.
        catalog.remove_disk(0);
        assert_eq!(add(&mut catalog, 0, &[1]), 1);
        assert_eq!(state(&mut catalog, 1), Some(State::Idle));
    }

    #[test]
    fn an_unusable_filesystem_fails_at_once() {
        let mut catalog = catalog(&[(0, &[1])]);
        let entry = entry(&mut catalog, 1);
        entry.start(1, NOW);
        entry.end(Ended::NotMounted, NOW);
        assert_eq!(entry.usable(NOW + NOW), Err(Refusal::Failed));
    }

    #[test]
    fn a_volume_survives_the_loss_of_its_disk() {
        let mut catalog = catalog(&[(0, &[1, 2])]);
        entry(&mut catalog, 1).start(1, NOW);
        catalog.remove_disk(0);
        assert_eq!(state(&mut catalog, 2), Some(State::Missing));
        assert_eq!(
            entry(&mut catalog, 2).usable(NOW),
            Err(Refusal::Missing),
            "disco assente"
        );
        // Con un altro numero, prima che il vecchio servizio finisca, e senza una partizione.
        assert_eq!(add(&mut catalog, 3, &[1]), 1);
        assert_eq!(state(&mut catalog, 1), Some(State::Active));
        assert_eq!(entry(&mut catalog, 1).disk, 3);
        assert_eq!(state(&mut catalog, 2), Some(State::Missing));
        assert_eq!(catalog.entries().len(), 2);
        let connection = |catalog: &mut Catalog<u32>, id| entry(catalog, id).describe().connection;
        assert_ne!(connection(&mut catalog, 1), connection(&mut catalog, 2));
    }

    #[test]
    fn a_service_without_its_disk_is_not_to_blame() {
        let mut catalog = catalog(&[(0, &[1])]);
        entry(&mut catalog, 1).start(1, NOW);
        catalog.remove_disk(0);
        entry(&mut catalog, 1).end(Ended::NotMounted, NOW);
        assert_eq!(state(&mut catalog, 1), Some(State::Missing));
        add(&mut catalog, 0, &[1]);
        assert_eq!(state(&mut catalog, 1), Some(State::Idle));
    }

    #[test]
    fn copies_and_unknown_partitions_are_not_used() {
        // Una copia del disco ha gli stessi identificatori: usarla rovinerebbe l'originale.
        let mut catalog = catalog(&[(0, &[1, 2, 2, 0]), (1, &[1])]);
        let states: Vec<_> = catalog
            .entries()
            .iter()
            .map(|entry| (entry.disk, entry.number, entry.describe().state))
            .collect();
        assert_eq!(
            states,
            [
                (0, 0, State::Idle),
                (0, 1, State::Idle),
                (0, 2, State::Unsupported),
                (0, 3, State::Unsupported),
                (1, 0, State::Unsupported),
            ]
        );
        assert_eq!(entry(&mut catalog, 1).disk, 0);

        let foreign = Partition {
            kind: Guid::new(5),
            ..partition(9)
        };
        catalog.add_disk(2, [(0, foreign)]);
        assert_eq!(state(&mut catalog, 9), Some(State::Unsupported));
    }

    #[test]
    fn the_list_has_a_limit() {
        let ids: Vec<u128> = (1..=100).collect();
        let mut catalog = catalog(&[(0, &ids)]);
        assert_eq!(catalog.entries().len(), MAX_VOLUMES);
        // I volumi assenti lasciano posto a quelli nuovi, tranne quelli ancora in uso.
        entry(&mut catalog, 5).start(1, NOW);
        catalog.remove_disk(0);
        let other: Vec<u128> = (1001..=1100).collect();
        assert_eq!(add(&mut catalog, 1, &other), MAX_VOLUMES - 1);
        assert_eq!(catalog.entries().len(), MAX_VOLUMES);
        assert_eq!(state(&mut catalog, 5), Some(State::Active));
    }
}
