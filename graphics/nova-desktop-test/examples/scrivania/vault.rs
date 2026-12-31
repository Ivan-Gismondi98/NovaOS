//! Archivio di password per RustyVault, vuoto all'inizio. La chiave di recupero cambia ogni volta, come nella macchina
//! virtuale: nelle immagini non si confronta.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::rc::Rc;
use std::time::Duration;

use nova_file_choice::Wanted;
use nova_password_archive::MAX_FILE;
use nova_ui::core::{Rect, SemanticNode};
use rusty_vault::{Answer, Services};

use crate::services as desktop;

/// Il file sul disco, che resta quando la finestra si chiude.
pub(crate) type Stored = Rc<RefCell<Option<Vec<u8>>>>;

pub(crate) struct Safe {
    file: Stored,
    /// La scrivania, che apre la finestra per scegliere dove salvare.
    desktop: desktop::Services,
}

impl Safe {
    pub(crate) fn new(desktop: desktop::Services, file: Stored) -> Self {
        Self { file, desktop }
    }
}

impl Services for Safe {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.file.borrow().clone())
    }

    fn save(&mut self, file: &[u8]) -> io::Result<()> {
        *self.file.borrow_mut() = Some(file.to_vec());
        Ok(())
    }

    fn now(&self) -> Duration {
        Duration::ZERO
    }

    fn date(&self) -> u64 {
        0
    }

    fn ask_place(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        self.desktop.ask_place(rusty_vault::TITLE, name, file);
        Ok(())
    }

    fn ask_copy(&mut self) -> Result<(), String> {
        let length = u32::try_from(MAX_FILE).ok();
        let wanted = length.and_then(|length| Wanted::new(&["vault"], length));
        let wanted = wanted.ok_or("richiesta errata")?;
        self.desktop.ask_file(rusty_vault::TITLE, wanted);
        Ok(())
    }

    fn answer(&mut self) -> Option<Answer> {
        if let Some(chosen) = self.desktop.take_chosen() {
            return Some(chosen.map_or(Answer::Cancelled, |file| Answer::Copy(file.content)));
        }
        let saved = self.desktop.take_saved()?;
        Some(saved.map_or(Answer::Cancelled, Answer::Saved))
    }
}

/// Lo stesso file, che la finestra delle password legge soltanto.
pub(crate) struct Archives(pub(crate) Stored);

impl nova_password_chooser::Services for Archives {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.0.borrow().clone())
    }

    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

pub(crate) fn random(target: &mut [u8]) -> io::Result<()> {
    File::open("/dev/urandom")?.read_exact(target)
}

/// La chiave di recupero: nove gruppi di caratteri.
pub(crate) fn random_text(node: &SemanticNode) -> Option<Rect> {
    let Rect {
        x,
        y,
        width,
        height,
    } = node.bounds;
    // Un'altra chiave può essere un po' più larga.
    let more = width * 0.3;
    (node.name.split('-').count() == 9).then(|| Rect::new(x, y, width + more, height))
}
