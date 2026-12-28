//! Ciò che le Impostazioni possono vedere e chiedere. Un thread risponde subito, l'altro lavora sui dischi.

use std::collections::BTreeMap;
use std::mem;

use nova_backup::{CopyId, Error, RecoveryKey};
use nova_backup_control::{
    Activity, Content, Disk, DiskId, Failure, Item, Outcome, Reply, Request, Saved, State,
};

/// Operazione chiesta dall'utente.
#[derive(Debug)]
pub enum Job {
    Create(DiskId),
    Adopt(DiskId, RecoveryKey),
    BackUp,
    /// Copia e nome della cartella nuova.
    Restore(CopyId, String),
    /// Copia, nome della cartella nuova e voce da ripristinare.
    RestoreItem(CopyId, String, String),
    Browse(CopyId),
}

/// I documenti di una copia: il percorso di ogni cartella e che cosa contiene.
pub type Listing = BTreeMap<String, Vec<Item>>;

impl Job {
    #[must_use]
    pub fn activity(&self) -> Activity {
        match self {
            Self::Create(_) | Self::Adopt(..) => Activity::Preparing,
            Self::BackUp => Activity::Copying,
            Self::Restore(..) | Self::RestoreItem(..) => Activity::Restoring,
            Self::Browse(_) => Activity::Reading,
        }
    }
}

#[derive(Debug, Default)]
pub struct Control {
    state: State,
    disks: Vec<Disk>,
    /// Dalla più recente.
    copies: Vec<Saved>,
    /// L'ultima copia letta.
    listing: Option<(CopyId, Listing)>,
    recovery: Option<RecoveryKey>,
    job: Option<Job>,
    is_watched: bool,
}

impl Control {
    /// Risposta a una richiesta, e se chi lavora va svegliato.
    pub fn answer(&mut self, request: &Request<'_>) -> (Reply, bool) {
        let job = match *request {
            Request::GetState => {
                // Prima che qualcuno li guardi, i dischi di chi non ha scelto le copie non si toccano.
                let is_first = !mem::replace(&mut self.is_watched, true);
                return (Reply::State(self.state), is_first);
            }
            Request::GetDisk(index) => {
                let disk = self.disks.get(usize::from(index)).cloned();
                return (Reply::Disk(disk), false);
            }
            Request::GetCopy(index) => {
                let copy = self.copies.get(usize::from(index)).copied();
                return (Reply::Copy(copy), false);
            }
            Request::GetItem(id, index, folder) => {
                let listing = self.listing.as_ref();
                let listing = listing.filter(|(copy, _)| copy.bytes() == id);
                let items = listing.and_then(|(_, listing)| listing.get(folder));
                let reply = items.map_or(Reply::Refused, |items| {
                    Reply::Item(items.get(usize::from(index)).cloned())
                });
                return (reply, false);
            }
            Request::GetRecoveryKey => {
                let key = self.recovery.as_ref().map(|key| key.text().to_string());
                return (Reply::RecoveryKey(key), false);
            }
            Request::ForgetRecoveryKey => {
                self.recovery = None;
                self.state.has_recovery_key = false;
                self.changed();
                return (Reply::Accepted, false);
            }
            Request::Create(disk) => self
                .has(|known| known.id == disk && known.content != Content::Own)
                .then_some(Job::Create(disk)),
            Request::Adopt(disk, text) => {
                let key = RecoveryKey::parse(text);
                let is_known = self.has(|known| known.id == disk);
                key.filter(|_| is_known).map(|key| Job::Adopt(disk, key))
            }
            Request::BackUp => self
                .has(|disk| disk.content == Content::Own)
                .then_some(Job::BackUp),
            Request::Restore(id, folder) => {
                self.copy(id).map(|copy| Job::Restore(copy, folder.into()))
            }
            Request::RestoreItem(id, folder, path) => self
                .copy(id)
                .map(|copy| Job::RestoreItem(copy, folder.into(), path.into())),
            Request::Browse(id) => self.copy(id).map(Job::Browse),
        };
        if self.state.activity != Activity::Idle {
            return (Reply::Busy, false);
        }
        let Some(job) = job else {
            return (Reply::Refused, false);
        };
        self.begin(job.activity());
        self.job = Some(job);
        (Reply::Accepted, true)
    }

    fn copy(&self, id: nova_backup_control::CopyId) -> Option<CopyId> {
        let is_known = self.copies.iter().any(|copy| copy.id == id);
        is_known.then(|| CopyId::from_bytes(id))
    }

    fn has(&self, is_wanted: impl Fn(&Disk) -> bool) -> bool {
        self.disks.iter().any(is_wanted)
    }

    fn changed(&mut self) {
        self.state.revision = self.state.revision.wrapping_add(1);
    }

    #[must_use]
    pub fn is_watched(&self) -> bool {
        self.is_watched
    }

    pub fn take_job(&mut self) -> Option<Job> {
        self.job.take()
    }

    pub fn begin(&mut self, activity: Activity) {
        self.state.activity = activity;
        self.state.outcome = None;
        self.changed();
    }

    pub fn finish(&mut self, outcome: Outcome) {
        self.state.activity = Activity::Idle;
        self.state.outcome = Some(outcome);
        self.changed();
    }

    /// La chiave di recupero di un archivio nuovo, da mostrare all'utente finché non la ha scritta.
    pub fn show(&mut self, recovery: RecoveryKey) {
        self.recovery = Some(recovery);
        self.state.has_recovery_key = true;
    }

    /// I documenti di una copia, da sfogliare.
    pub fn set_listing(&mut self, copy: CopyId, listing: Listing) {
        self.listing = Some((copy, listing));
    }

    pub fn set_archive(&mut self, has_archive: bool) {
        if self.state.has_archive != has_archive {
            self.state.has_archive = has_archive;
            self.changed();
        }
    }

    /// Dischi collegati adesso, e quanti altri non vanno bene. Di quelli già noti resta ciò che si sa.
    pub fn set_disks(&mut self, disks: Vec<Disk>, unsuitable: u8) {
        if self.disks != disks || self.state.unsuitable != unsuitable {
            self.disks = disks;
            self.state.unsuitable = unsuitable;
            if !self.has(|disk| disk.content == Content::Own) {
                self.copies.clear();
                self.listing = None;
            }
            self.changed();
        }
    }

    #[must_use]
    pub fn disks(&self) -> &[Disk] {
        &self.disks
    }

    /// Ciò che un disco contiene. Le copie si mostrano solo se si aprono con la chiave dell'utente.
    pub fn set_content(&mut self, id: &DiskId, content: Content, mut copies: Vec<Saved>) {
        let Some(disk) = self.disks.iter_mut().find(|disk| disk.id == *id) else {
            return;
        };
        let was_own = disk.content == Content::Own;
        let is_new = disk.content != content;
        disk.content = content;
        copies.sort_by_key(|copy| std::cmp::Reverse((copy.time, copy.id)));
        let is_own = content == Content::Own;
        if is_new || (is_own && self.copies != copies) {
            if is_own || was_own {
                self.copies = copies;
            }
            self.changed();
        }
    }
}

/// Perché un'operazione non è riuscita, per l'utente.
#[must_use]
pub fn failure(error: &Error) -> Failure {
    match error {
        Error::Key => Failure::WrongKey,
        Error::NotEmpty => Failure::NotEmpty,
        Error::Damaged | Error::Format => Failure::Damaged,
        Error::Io(_) | Error::Name | Error::NotFound => Failure::Disk,
    }
}
