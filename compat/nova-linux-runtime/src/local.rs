//! Prese locali che il programma trova già pronte: le finestre, il suono e il portale per scegliere un file.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use nova_linux_abi::Errno;

use crate::files::{Files, Open};
use crate::memory::Memory;
use crate::portal::{self, Portal};
use crate::pulse::{self, Music};
use crate::sockets::Waited;
use crate::wayland::{self, Screen};

pub(crate) enum Local {
    Screen(Box<Screen>),
    Music(Music),
    Portal(Portal),
    /// Offerta dal programma agli altri, che non la vedono: nessuno si collega.
    Offered,
}

impl Local {
    /// Senza il servizio la presa non esiste.
    pub(crate) fn open(path: &[u8], files: &Files) -> Result<Self, Errno> {
        let services = files.services();
        match path {
            wayland::SOCKET => {
                let door = services.display.as_ref().ok_or(Errno::NotFound)?;
                Screen::open(door, &services.windowed).map(|screen| Self::Screen(Box::new(screen)))
            }
            pulse::SOCKET => {
                let audio = services.audio.as_ref().ok_or(Errno::NotFound)?;
                Ok(Self::Music(Music::new(Rc::clone(audio))))
            }
            portal::SOCKET => {
                let door = files.document_door().ok_or(Errno::NotFound)?;
                Ok(Self::Portal(Portal::new(Rc::clone(door))))
            }
            _ => Err(Errno::NotFound),
        }
    }

    /// Byte e file inviati dal programma: si prende sempre tutto.
    pub(crate) fn send(
        &self,
        memory: &Memory,
        data: &[u8],
        files: Vec<Rc<Open>>,
    ) -> Result<usize, Errno> {
        match self {
            Self::Screen(screen) => screen.send(memory, data, files),
            Self::Music(music) => music.send(data),
            Self::Portal(portal) => portal.send(data),
            Self::Offered => Err(Errno::NotConnected),
        }
    }

    /// Al massimo `limit` byte per il programma, e i file che li accompagnano. Niente quando la connessione è finita.
    pub(crate) fn receive(
        &self,
        limit: usize,
        changed: &Cell<bool>,
    ) -> Result<(Vec<u8>, Vec<Rc<Open>>), Errno> {
        match self {
            Self::Screen(screen) => screen.receive(limit, changed),
            Self::Music(music) => Ok((music.receive(limit, changed)?, Vec::new())),
            Self::Portal(portal) => Ok((portal.receive(limit, changed)?, Vec::new())),
            Self::Offered => Err(Errno::NotConnected),
        }
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self, changed: &Cell<bool>) -> u16 {
        match self {
            Self::Screen(screen) => screen.events(changed),
            Self::Music(music) => music.events(changed),
            Self::Portal(portal) => portal.events(changed),
            Self::Offered => 0,
        }
    }

    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        match self {
            Self::Screen(screen) => screen.waited(list),
            Self::Music(music) => music.waited(list),
            Self::Portal(portal) => portal.waited(list),
            Self::Offered => {}
        }
    }
}
