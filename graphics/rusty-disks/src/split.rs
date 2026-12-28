//! Divisione di un disco esterno in volumi: se ne crea uno nello spazio libero, o se ne elimina uno.
//!
//! Gli altri volumi non cambiano mai. Un volume si elimina solo dopo aver mostrato che cosa contiene, con una conferma.

use nova_disk_repair::protocol::{Failure, Target};
use nova_ui::core::{TextEdit, WidgetId};
use nova_ui::size;
use nova_volumes::Label;
use nova_volumes::external::{Area, Disk, DiskState, Format};

use crate::repair::{Disks, Volume};
use crate::text;
use crate::view::{CANCEL, CREATE, DELETE, ERASE, FREE, KEEP, KIND, MAKE, MIB, PART, PROCEED};

const NOT_CREATED: &str = "Il volume non è stato creato. Il disco è rimasto com'era.";

/// Disco esterno con ciò che se ne può fare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub disk: Disk,
    /// Spazi liberi. `None` se il disco non si può dividere.
    pub free: Option<Vec<Area>>,
}

/// Contenuto di un volume, per chi sta per eliminarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    /// Primi nomi nella cartella principale, e quanti sono in tutto.
    Files {
        names: Vec<String>,
        count: u64,
        has_backups: bool,
    },
    /// Il volume non si apre.
    Unreadable,
    /// Un altro programma lo sta usando.
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Volume(Target),
    Free { disk: u32, area: Area },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Scelta di un volume o di uno spazio libero.
    List,
    Create(New),
    Delete(Removal),
    /// Il volume nuovo si sta preparando: disco, e volumi che aveva prima.
    Creating {
        disk: u32,
        before: Vec<Target>,
    },
}

/// Volume da creare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct New {
    pub(crate) disk: Disk,
    pub(crate) area: Area,
    pub(crate) format: Format,
    pub(crate) sectors: u64,
    pub(crate) name: TextEdit,
}

impl New {
    /// `None` se il nome non si può usare. Vuoto se l'utente non ne vuole uno.
    pub(crate) fn label(&self) -> Option<Label> {
        Label::new(self.name.text().trim())
    }

    pub(crate) fn range(&self) -> (u64, u64) {
        (self.format.smallest_volume(), self.area.sectors)
    }

    pub(crate) fn allows(&self, format: Format) -> bool {
        self.area.sectors >= format.smallest_volume()
    }

    pub(crate) fn set_length(&mut self, position: f32) {
        let (least, most) = self.range();
        let steps = (most - least) / MIB;
        let step = (steps as f64 * f64::from(position)).round() as u64;
        self.sectors = least + step.min(steps) * MIB;
    }

    fn set_format(&mut self, format: Format) {
        if self.allows(format) {
            self.format = format;
            self.sectors = self.sectors.max(self.range().0);
        }
    }
}

/// Volume da eliminare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Removal {
    pub(crate) volume: Volume,
    pub(crate) contents: Contents,
    /// Comincia da «Non eliminare».
    pub(crate) is_confirmed: bool,
}

pub(crate) struct Split {
    pub(crate) drives: Vec<Drive>,
    pub(crate) volumes: Vec<Volume>,
    pub(crate) chosen: Option<Part>,
    pub(crate) step: Step,
    pub(crate) message: Option<String>,
    /// Domande mostrate: ognuna è diversa per un lettore dello schermo.
    pub(crate) questions: u32,
}

impl Split {
    pub(crate) fn new() -> Self {
        Self {
            drives: Vec::new(),
            volumes: Vec::new(),
            chosen: None,
            step: Step::List,
            message: None,
            questions: 0,
        }
    }

    /// Spazi liberi in cui sta almeno il volume più piccolo.
    pub(crate) fn free(drive: &Drive) -> impl Iterator<Item = Area> {
        let areas = drive.free.iter().flatten().copied();
        areas.filter(|area| area.sectors >= Format::ExFat.smallest_volume())
    }

    fn parts(&self) -> impl Iterator<Item = Part> {
        let volumes = self.volumes.iter();
        let volumes = volumes.map(|volume| Part::Volume(volume.target));
        let free = self.drives.iter().flat_map(|drive| {
            let disk = drive.disk.number;
            Self::free(drive).map(move |area| Part::Free { disk, area })
        });
        volumes.chain(free)
    }

    /// Vero se qualcosa è cambiato.
    pub(crate) fn look(&mut self, disks: &mut dyn Disks) -> bool {
        let (drives, volumes) = (disks.drives(), disks.volumes());
        if drives == self.drives && volumes == self.volumes {
            return false;
        }
        (self.drives, self.volumes) = (drives, volumes);
        self.chosen = (self.chosen).filter(|chosen| self.parts().any(|part| part == *chosen));
        // La domanda aperta riguarda un disco che non è più quello.
        let is_there = match &self.step {
            Step::List | Step::Creating { .. } => true,
            Step::Create(new) => self.drives.iter().any(|drive| drive.disk == new.disk),
            Step::Delete(removal) => {
                let mut volumes = self.volumes.iter();
                volumes.any(|volume| volume.target == removal.volume.target)
            }
        };
        if !is_there {
            self.finish(Some(text::division(Failure::Missing).into()));
        }
        true
    }

    fn finish(&mut self, message: Option<String>) {
        self.step = Step::List;
        self.message = message;
    }

    fn ask(&mut self, step: Step) {
        self.questions += 1;
        self.message = None;
        self.step = step;
    }

    /// Il volume nuovo è pronto, oppure non è riuscito.
    pub(crate) fn work(&mut self, disks: &mut dyn Disks) -> bool {
        let is_changed = self.look(disks);
        let Step::Creating { disk, before } = &self.step else {
            return is_changed;
        };
        let mut drives = self.drives.iter();
        let message = match drives.find(|drive| drive.disk.number == *disk) {
            Some(drive) if drive.disk.state == DiskState::Preparing => return is_changed,
            None => text::division(Failure::Missing).to_owned(),
            Some(_) => {
                let volumes = self.volumes.iter();
                let mut volumes = volumes.filter(|volume| volume.disk == *disk);
                let known = |id| before.iter().any(|target| target.id == id);
                let new = volumes.find(|volume| !known(volume.target.id));
                self.chosen = new.map(|volume| Part::Volume(volume.target));
                new.map_or_else(
                    || NOT_CREATED.to_owned(),
                    |volume| format!("Fatto: il volume nuovo è di {}.", size(volume.size)),
                )
            }
        };
        self.finish(Some(message));
        true
    }

    pub(crate) fn activate(&mut self, id: WidgetId, disks: &mut dyn Disks) {
        match (&mut self.step, id) {
            (Step::List, CREATE) => self.start_creating(),
            (Step::List, DELETE) => self.start_deleting(disks),
            (Step::List, _) => {
                let volumes = (0..).zip(&self.volumes);
                let volumes =
                    volumes.map(|(index, volume)| (PART.item(index), Part::Volume(volume.target)));
                let free = self
                    .parts()
                    .filter(|part| matches!(part, Part::Free { .. }));
                let free = (0..)
                    .zip(free)
                    .map(|(index, part)| (FREE.item(index), part));
                let found = volumes.chain(free).find(|(widget, _)| *widget == id);
                if let Some((_, part)) = found {
                    self.chosen = Some(part);
                    self.message = None;
                }
            }
            (Step::Create(_) | Step::Delete(_), CANCEL) => self.finish(None),
            (Step::Create(new), MAKE) => {
                let Some(label) = new.label() else {
                    return;
                };
                let area = Area {
                    sectors: new.sectors,
                    ..new.area
                };
                let (disk, format) = (new.disk, new.format);
                let volumes = self.volumes.iter();
                let volumes = volumes.filter(|volume| volume.disk == disk.number);
                let before = volumes.map(|volume| volume.target).collect();
                match disks.create(&disk, &area, format, &label) {
                    Ok(()) => {
                        self.ask(Step::Creating {
                            disk: disk.number,
                            before,
                        });
                    }
                    Err(failure) => self.finish(Some(text::division(failure).into())),
                }
            }
            (Step::Create(new), _) => {
                for format in [Format::ExFat, Format::Ext4] {
                    if KIND.item(format as u32) == id {
                        new.set_format(format);
                    }
                }
            }
            (Step::Delete(removal), KEEP) => removal.is_confirmed = false,
            (Step::Delete(removal), ERASE) => removal.is_confirmed = true,
            (Step::Delete(removal), PROCEED) => {
                if !removal.is_confirmed {
                    return self.finish(None);
                }
                let result = disks.delete(&removal.volume.target);
                let message = match result {
                    Ok(()) => "Il volume non c'è più, e il suo spazio è libero.",
                    Err(failure) => text::division(failure),
                };
                self.finish(Some(message.into()));
                self.look(disks);
            }
            _ => {}
        }
    }

    fn start_creating(&mut self) {
        let Some(Part::Free { disk, area }) = self.chosen else {
            return;
        };
        let mut drives = self.drives.iter();
        if let Some(drive) = drives.find(|drive| drive.disk.number == disk) {
            self.ask(Step::Create(New {
                disk: drive.disk,
                area,
                format: Format::ExFat,
                sectors: area.sectors,
                name: TextEdit::default(),
            }));
        }
    }

    fn start_deleting(&mut self, disks: &mut dyn Disks) {
        let Some(Part::Volume(target)) = self.chosen else {
            return;
        };
        let mut volumes = self.volumes.iter();
        let Some(volume) = volumes.find(|volume| volume.target == target).cloned() else {
            return;
        };
        match disks.contents(&target) {
            Contents::Busy => self.message = Some(text::division(Failure::Busy).into()),
            contents => self.ask(Step::Delete(Removal {
                volume,
                contents,
                is_confirmed: false,
            })),
        }
    }

    pub(crate) fn is_working(&self) -> bool {
        matches!(self.step, Step::Creating { .. })
    }
}
