use nova_display_protocol::{MAX_CLIPBOARD, PIXEL_LENGTH, Request, Size, TitleImage};
use nova_rt::Rights;
use nova_rt::memory::{Mapping, SharedMemory};

use crate::{Display, Error};

const PAGE: usize = 4096;

/// Memoria che solo questo programma e il servizio possono raggiungere.
fn memory(length: usize, rights: Rights) -> Result<(Mapping, nova_rt::ipc::Handle), Error> {
    let shared = SharedMemory::new(length.next_multiple_of(PAGE)).map_err(|_| Error::Memory)?;
    let mapping = shared.map(true).map_err(|_| Error::Memory)?;
    let handle = shared.0.duplicate(rights | Rights::TRANSFER);
    Ok((mapping, handle.map_err(|_| Error::Memory)?))
}

/// Consegna un titolo disegnato dalla scrivania, lungo [`TitleImage::length`] byte.
pub fn draw_title(display: &Display, image: TitleImage, coverage: &[u8]) -> Result<(), Error> {
    let (mapping, handle) = memory(coverage.len(), Rights::READ)?;
    mapping.write(0, coverage);
    display.send(&Request::DrawTitle(image), Some(handle))
}

/// Lettura degli appunti in attesa di [`crate::EventKind::Pasted`].
#[derive(Debug)]
pub struct Clipboard(Mapping);

impl Clipboard {
    /// Copia un testo negli appunti. Quelli troppo lunghi, oltre [`MAX_CLIPBOARD`], si rifiutano: il
    /// risultato è falso. Se l'utente non sta usando il programma arriva
    /// [`crate::EventKind::Denied`].
    pub fn copy(display: &Display, text: &str) -> Result<bool, Error> {
        Self::send(display, text, Request::Copy)
    }

    /// Come [`Self::copy`], per una password: dopo un minuto sparisce dagli appunti.
    pub fn copy_briefly(display: &Display, text: &str) -> Result<bool, Error> {
        Self::send(display, text, Request::CopyBriefly)
    }

    fn send(display: &Display, text: &str, request: fn(u32) -> Request) -> Result<bool, Error> {
        if text.len() > MAX_CLIPBOARD {
            return Ok(false);
        }
        let (mapping, handle) = memory(text.len().max(1), Rights::READ)?;
        mapping.write(0, text.as_bytes());
        display.send(&request(text.len() as u32), Some(handle))?;
        Ok(true)
    }

    /// Chiede gli appunti.
    pub fn request(display: &Display) -> Result<Self, Error> {
        Self::ask(display, &Request::Paste)
    }

    /// Consegna ciò che l'utente ha trascinato via, dopo [`crate::EventKind::CargoWanted`]. Oltre [`MAX_CLIPBOARD`] il
    /// risultato è falso, e chi doveva riceverlo non riceve nulla.
    pub fn give(display: &Display, text: &str) -> Result<bool, Error> {
        Self::send(display, text, Request::GiveCargo)
    }

    /// Chiede ciò che l'utente ha lasciato su una finestra, dopo [`crate::EventKind::CargoLanded`]. La risposta è la
    /// stessa di [`Self::request`].
    pub fn receive(display: &Display) -> Result<Self, Error> {
        Self::ask(display, &Request::ReadCargo)
    }

    fn ask(display: &Display, request: &Request) -> Result<Self, Error> {
        let (mapping, handle) = memory(MAX_CLIPBOARD, Rights::READ | Rights::WRITE)?;
        display.send(request, Some(handle))?;
        Ok(Self(mapping))
    }

    /// Copia i primi byte del testo in `target`. La lunghezza è quella indicata dall'evento.
    pub fn read(&self, target: &mut [u8]) {
        self.0.read(0, target);
    }
}

/// Immagine dello schermo in attesa di [`crate::EventKind::Captured`].
#[derive(Debug)]
pub struct Capture(Mapping);

impl Capture {
    /// Chiede ciò che mostra uno schermo, a partire da zero. Se è più grande di `size`, in pixel, l'evento ne
    /// indica le dimensioni ma l'immagine non c'è.
    pub fn request(display: &Display, screen: u32, size: Size) -> Result<Self, Error> {
        let length = size.width() as usize * size.height() as usize * PIXEL_LENGTH;
        let (mapping, handle) = memory(length, Rights::READ | Rights::WRITE)?;
        display.send(&Request::Capture(screen), Some(handle))?;
        Ok(Self(mapping))
    }

    /// Copia una parte dell'immagine: rosso, verde, blu e opacità, una riga dopo l'altra.
    pub fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }
}
