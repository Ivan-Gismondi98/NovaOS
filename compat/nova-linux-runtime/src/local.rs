//! Prese locali che il programma trova già pronte: le finestre e il suono.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use nova_linux_abi::Errno;

use crate::files::{Open, Services};
use crate::memory::Memory;
use crate::pulse::{self, Music};
use crate::sockets::Waited;
use crate::wayland::{self, Screen};

pub(crate) enum Local {
    Screen(Box<Screen>),
    Music(Music),
}

impl Local {
    /// Senza il servizio la presa non esiste.
    pub(crate) fn open(path: &[u8], services: &Services) -> Result<Self, Errno> {
        match path {
            wayland::SOCKET => {
                let door = services.display.as_ref().ok_or(Errno::NotFound)?;
                Screen::open(door, &services.windowed).map(|screen| Self::Screen(Box::new(screen)))
            }
            pulse::SOCKET => {
                let audio = services.audio.as_ref().ok_or(Errno::NotFound)?;
                Ok(Self::Music(Music::new(Rc::clone(audio))))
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
        }
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self, changed: &Cell<bool>) -> u16 {
        match self {
            Self::Screen(screen) => screen.events(changed),
            Self::Music(music) => music.events(changed),
        }
    }

    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        match self {
            Self::Screen(screen) => screen.waited(list),
            Self::Music(music) => music.waited(list),
        }
    }
}
