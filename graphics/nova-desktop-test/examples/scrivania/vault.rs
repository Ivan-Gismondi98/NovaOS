//! Archivio di password per RustyVault, vuoto all'inizio. La chiave di recupero cambia ogni volta, come nella macchina
//! virtuale: nelle immagini non si confronta.

use std::fs::File;
use std::io::{self, Read};
use std::time::Duration;

use nova_ui::core::{Rect, SemanticNode};
use rusty_vault::{Answer, Services};

use crate::services as desktop;

pub(crate) struct Safe {
    file: Option<Vec<u8>>,
    /// La scrivania, che apre la finestra per scegliere dove salvare.
    desktop: desktop::Services,
}

impl Safe {
    pub(crate) fn new(desktop: desktop::Services) -> Self {
        Self {
            file: None,
            desktop,
        }
    }
}

impl Services for Safe {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.file.clone())
    }

    fn save(&mut self, file: &[u8]) -> io::Result<()> {
        self.file = Some(file.to_vec());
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
        Err("La prova non usa copie.".into())
    }

    fn answer(&mut self) -> Option<Answer> {
        let saved = self.desktop.take_saved()?;
        Some(saved.map_or(Answer::Cancelled, Answer::Saved))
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
