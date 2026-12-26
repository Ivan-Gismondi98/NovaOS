//! Messaggi di una scheda grafica VirtIO, senza calcoli in tre dimensioni.

use core::time::Duration;

use nova_driver::Error;
use nova_driver::virtio::InterruptQueue;
use nova_rt::device::Control;
use nova_screen::{Area, CURSOR_SIDE, Description, Edid, MAX_SCREENS, MAX_SIDE, Size};
use nova_virtio::{Buffer, Registers, Transport};

/// Tempo concesso alla scheda per un comando, inferiore a quello del gestore.
const TIMEOUT: Duration = Duration::from_secs(2);
const PAGE: usize = 4096;
/// Posizione della risposta nella pagina dei comandi.
const ANSWER: usize = 2048;

/// Comandi.
const GET_SCREENS: u32 = 0x100;
const CREATE_IMAGE: u32 = 0x101;
const DELETE_IMAGE: u32 = 0x102;
const SET_SCREEN: u32 = 0x103;
const UPDATE_SCREEN: u32 = 0x104;
const READ_MEMORY: u32 = 0x105;
const ATTACH_MEMORY: u32 = 0x106;
const DETACH_MEMORY: u32 = 0x107;
const GET_EDID: u32 = 0x10a;
const UPDATE_CURSOR: u32 = 0x300;
const MOVE_CURSOR: u32 = 0x301;

/// Risposte. Da [`FAILURE`] in su sono errori.
const OK: u32 = 0x1100;
const FAILURE: u32 = 0x1200;

/// Byte prima dei dati di ogni comando e risposta.
const HEADER: usize = 24;
/// Le schede ne descrivono sempre sedici, di 24 byte ciascuno.
const SCREENS_LENGTH: usize = 16 * 24;
const EDID_LENGTH: usize = 1024;

/// Blocchi di memoria di un'immagine, al massimo.
pub(crate) const MAX_BLOCKS: usize = 64;

const _: () = assert!(HEADER + 8 + MAX_BLOCKS * 16 <= ANSWER);
const _: () = assert!(HEADER + 8 + EDID_LENGTH <= PAGE - ANSWER);

/// Formati dei punti.
#[derive(Clone, Copy)]
pub(crate) enum Format {
    /// Blu, verde, rosso e opacità.
    Transparent = 1,
    /// L'ultimo byte si ignora.
    Opaque = 2,
}

/// Parte contigua di memoria, con l'indirizzo per la scheda.
#[derive(Clone, Copy, Default)]
pub(crate) struct Block {
    pub(crate) address: u64,
    pub(crate) length: u32,
}

/// Una coda con la propria memoria.
struct Commands {
    queue: InterruptQueue,
    memory: Registers,
    address: u64,
}

pub(crate) struct Device {
    commands: Commands,
    cursor: Commands,
}

impl Commands {
    fn new(control: &Control, transport: &Transport, index: u16) -> Result<Self, Error> {
        let memory = control.map_memory(PAGE)?;
        Ok(Self {
            queue: InterruptQueue::new(control, transport, index, 8)?,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
            // la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
        })
    }

    /// Scrive un numero di 32 bit tra i dati del prossimo comando.
    fn set(&self, index: usize, value: u32) {
        self.memory.write(HEADER + index * 4, value);
    }

    /// Esegue un comando con `words` numeri. `answer` è lo spazio per i dati della risposta, di cui
    /// restituisce il tipo.
    fn run(&mut self, command: u32, words: usize, answer: usize) -> Result<u32, Error> {
        self.start(command, words, Some(answer))?;
        let length = self.queue.complete(TIMEOUT)?.length as usize;
        let kind = self.memory.read(ANSWER);
        // Un errore non ha dati.
        let expected = if kind < FAILURE { answer } else { 0 };
        if length < HEADER + expected || kind < OK {
            return Err(nova_virtio::Error::Response.into());
        }
        Ok(kind)
    }

    fn start(&mut self, command: u32, words: usize, answer: Option<usize>) -> Result<(), Error> {
        self.memory.write(0, command);
        // Il resto dell'intestazione è sempre zero.
        let request = Buffer {
            address: self.address,
            length: (HEADER + words * 4) as u32,
            writable: false,
        };
        let response = Buffer {
            address: self.address + ANSWER as u64,
            length: (HEADER + answer.unwrap_or(0)) as u32,
            writable: true,
        };
        self.memory.write(ANSWER, 0_u32);
        let buffers = [request, response];
        let count = 1 + usize::from(answer.is_some());
        // SAFETY: nessun riferimento Rust indica mai questa memoria. Se la risposta non arriva il
        // driver termina e il kernel ripristina la scheda prima di liberarla.
        unsafe { self.queue.submit(&buffers[..count]) }.ok_or(nova_virtio::Error::Queue)?;
        Ok(())
    }

    /// Esegue un comando senza dati di risposta. Restituisce `false` se la scheda rifiuta.
    fn ask<const N: usize>(&mut self, command: u32, words: [u32; N]) -> Result<bool, Error> {
        for (index, word) in words.into_iter().enumerate() {
            self.set(index, word);
        }
        Ok(self.run(command, N, 0)? < FAILURE)
    }

    /// Come [`Self::ask`], quando un rifiuto indica una scheda guasta.
    fn require<const N: usize>(&mut self, command: u32, words: [u32; N]) -> Result<(), Error> {
        if self.ask(command, words)? {
            Ok(())
        } else {
            Err(nova_virtio::Error::Response.into())
        }
    }
}

impl Device {
    pub(crate) fn new(control: &Control, transport: &Transport) -> Result<Self, Error> {
        Ok(Self {
            commands: Commands::new(control, transport, 0)?,
            cursor: Commands::new(control, transport, 1)?,
        })
    }

    /// Legge dimensioni e dati dei primi `count` schermi.
    pub(crate) fn describe(
        &mut self,
        count: usize,
        has_edid: bool,
    ) -> Result<[Description; MAX_SCREENS], Error> {
        let mut screens = [Description::default(); MAX_SCREENS];
        if self.commands.run(GET_SCREENS, 0, SCREENS_LENGTH)? >= FAILURE {
            return Err(nova_virtio::Error::Response.into());
        }
        for (index, screen) in screens.iter_mut().enumerate().take(count) {
            screen.screens = count as u32;
            screen.has_cursor = true;
            let word = |position: usize| -> u32 {
                let start = ANSWER + HEADER + index * 24;
                self.commands.memory.read(start + position * 4)
            };
            let [width, height, enabled] = [word(2), word(3), word(4)];
            let sides = 1..=MAX_SIDE;
            if enabled != 0 && sides.contains(&width) && sides.contains(&height) {
                (screen.width, screen.height) = (width, height);
            }
        }
        let connected = screens.iter_mut().enumerate();
        for (index, screen) in connected.filter(|(_, screen)| screen.is_connected() && has_edid) {
            let size = Size {
                width: screen.width,
                height: screen.height,
            };
            if let Some(edid) = self.edid(index as u32)? {
                (screen.width_mm, screen.height_mm) = (edid.width_mm, edid.height_mm);
                // La frequenza vale solo per la dimensione a cui si riferisce.
                if edid.size == size {
                    screen.refresh = edid.refresh;
                }
            }
        }
        Ok(screens)
    }

    fn edid(&mut self, screen: u32) -> Result<Option<Edid>, Error> {
        self.commands.set(0, screen);
        self.commands.set(1, 0);
        if self.commands.run(GET_EDID, 2, 8 + EDID_LENGTH)? >= FAILURE {
            return Ok(None);
        }
        let length: u32 = self.commands.memory.read(ANSWER + HEADER);
        let mut data = [0; 128];
        self.commands
            .memory
            .read_bytes(ANSWER + HEADER + 8, &mut data);
        Ok((length as usize >= data.len())
            .then(|| Edid::decode(&data))
            .flatten())
    }

    /// Crea un'immagine della scheda, collegata a memoria che questa può leggere. Restituisce `false`
    /// se la scheda rifiuta, per esempio perché non ha abbastanza memoria.
    ///
    /// # Panics
    ///
    /// Se i blocchi sono più di [`MAX_BLOCKS`].
    pub(crate) fn create(
        &mut self,
        image: u32,
        size: Size,
        format: Format,
        blocks: &[Block],
    ) -> Result<bool, Error> {
        assert!(blocks.len() <= MAX_BLOCKS, "troppi blocchi");
        let words = [image, format as u32, size.width, size.height];
        if !self.commands.ask(CREATE_IMAGE, words)? {
            return Ok(false);
        }
        self.commands.set(0, image);
        self.commands.set(1, blocks.len() as u32);
        for (index, block) in blocks.iter().enumerate() {
            let first = 2 + index * 4;
            self.commands.set(first, block.address as u32);
            self.commands.set(first + 1, (block.address >> 32) as u32);
            self.commands.set(first + 2, block.length);
            self.commands.set(first + 3, 0);
        }
        let words = 2 + blocks.len() * 4;
        if self.commands.run(ATTACH_MEMORY, words, 0)? >= FAILURE {
            self.commands.require(DELETE_IMAGE, [image, 0])?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Elimina un'immagine. Alla fine la scheda non usa più la sua memoria.
    pub(crate) fn delete(&mut self, image: u32) -> Result<(), Error> {
        self.commands.require(DETACH_MEMORY, [image, 0])?;
        self.commands.require(DELETE_IMAGE, [image, 0])
    }

    /// Copia nella scheda una zona dalla memoria di un'immagine, larga `width` punti.
    pub(crate) fn read(&mut self, image: u32, width: u32, area: Area) -> Result<(), Error> {
        let start = (u64::from(area.y) * u64::from(width) + u64::from(area.x)) * 4;
        let [x, y, width, height] = [area.x, area.y, area.width, area.height];
        let (low, high) = (start as u32, (start >> 32) as u32);
        let words = [x, y, width, height, low, high, image, 0];
        self.commands.require(READ_MEMORY, words)
    }

    /// Porta sullo schermo una zona già copiata.
    pub(crate) fn update(&mut self, image: u32, area: Area) -> Result<(), Error> {
        let words = [area.x, area.y, area.width, area.height, image, 0];
        self.commands.require(UPDATE_SCREEN, words)
    }

    /// Sceglie l'immagine di uno schermo. Senza immagine lo spegne.
    pub(crate) fn select(&mut self, screen: u32, image: Option<(u32, Size)>) -> Result<(), Error> {
        let (image, size) = image.map_or((0, [0; 2]), |(image, size)| {
            (image, [size.width, size.height])
        });
        let words = [0, 0, size[0], size[1], screen, image];
        self.commands.require(SET_SCREEN, words)
    }

    /// Mostra il puntatore con un'immagine, o lo nasconde se l'immagine è zero.
    pub(crate) fn set_cursor(
        &mut self,
        position: [u32; 3],
        image: u32,
        spot: [u32; 2],
    ) -> Result<(), Error> {
        self.send_cursor(UPDATE_CURSOR, position, image, spot)
    }

    pub(crate) fn move_cursor(&mut self, position: [u32; 3]) -> Result<(), Error> {
        self.send_cursor(MOVE_CURSOR, position, 0, [0; 2])
    }

    fn send_cursor(
        &mut self,
        command: u32,
        [screen, x, y]: [u32; 3],
        image: u32,
        spot: [u32; 2],
    ) -> Result<(), Error> {
        debug_assert!(spot.iter().all(|side| *side < CURSOR_SIDE));
        let words = [screen, x, y, 0, image, spot[0], spot[1], 0];
        for (index, word) in words.into_iter().enumerate() {
            self.cursor.set(index, word);
        }
        // Questa coda non ha risposte.
        self.cursor.start(command, words.len(), None)?;
        self.cursor.queue.complete(TIMEOUT)?;
        Ok(())
    }
}
