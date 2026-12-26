//! Scheda grafica VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-screen`.
//!
//! La scheda legge direttamente le immagini del client, e solo quelle. Non sa disegnare: copia zone di memoria
//! sullo schermo e sovrappone il puntatore.

#![no_std]

mod device;

use nova_driver::virtio::transport;
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::device::Control;
use nova_rt::ipc::{Event, Handle};
use nova_rt::memory::SharedMemory;
use nova_rt::{CONTIGUOUS_MEMORY, CallError, MEMORY_BLOCK, Rights};
use nova_screen::{
    Area, CURSOR_LENGTH, CURSOR_SIDE, Description, MAX_SCREENS, PROTOCOL, Request, Size, reply,
};
use nova_virtio::{FIRST_DEVICE, Registers, VENDOR, kind};

use crate::device::{Block, Device, Format, MAX_BLOCKS};

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "schermo",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::GRAPHICS,
        }),
        None,
        None,
        None,
    ],
    memory_access: true,
    is_realtime: false,
    pages: 400,
    response_limit: 10_000,
};

/// La scheda fornisce i dati degli schermi.
const EDID: u64 = 1 << 1;

/// Registri della scheda: cambiamenti avvenuti, da azzerare in quello successivo, e numero di schermi.
const CHANGES: usize = 0;
const CLEAR_CHANGES: usize = 4;
const SCREENS: usize = 8;
const REGISTERS_LENGTH: usize = 16;
/// Interrupt dei cambiamenti, dopo quelli delle due code.
const CHANGES_INTERRUPT: u16 = 2;

/// Immagine del puntatore nella scheda. Quelle degli schermi hanno i numeri successivi.
const CURSOR: u32 = 1;
const CURSOR_SIZE: Size = Size {
    width: CURSOR_SIDE,
    height: CURSOR_SIDE,
};

const _: () = assert!(
    MAX_BLOCKS as u64 == nova_rt::MAX_SHARED_MEMORY / MEMORY_BLOCK,
    "la memoria più grande non sta in un comando"
);

pub struct ScreenDriver {
    device: Device,
    registers: Registers,
    has_edid: bool,
    count: usize,
    descriptions: [Description; MAX_SCREENS],
    changes: Event,
    is_changed: bool,
    images: [Option<Image>; MAX_SCREENS],
    cursor: Cursor,
    /// Client che possiede gli schermi e suo evento.
    owner: Option<(usize, Event)>,
    control: Control,
}

/// Immagine di uno schermo.
struct Image {
    /// Numero per la scheda.
    number: u32,
    size: Size,
    /// Indirizzo della memoria per la scheda.
    address: u64,
}

struct Cursor {
    memory: Registers,
    /// Punto attivo, dopo che il client ha fornito un'immagine.
    spot: Option<[u32; 2]>,
    /// Schermo e posizione, se il puntatore è visibile.
    position: Option<[u32; 3]>,
}

impl Driver for ScreenDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        let accepted = transport.start(EDID)?;
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= REGISTERS_LENGTH)
            .ok_or(nova_virtio::Error::Layout)?;
        let mut device = Device::new(&control, &transport)?;
        let changes = control.connect_interrupt(CHANGES_INTERRUPT)?;
        transport.connect_changes(CHANGES_INTERRUPT)?;
        transport.finish();

        let memory = control.map_memory(CURSOR_LENGTH)?;
        let block = Block {
            address: memory.address,
            length: memory.length as u32,
        };
        if !device.create(CURSOR, CURSOR_SIZE, Format::Transparent, &[block])? {
            return Err(nova_virtio::Error::Response.into());
        }
        let has_edid = accepted & EDID != 0;
        let count = (registers.read::<u32>(SCREENS) as usize).min(MAX_SCREENS);
        let descriptions = device.describe(count, has_edid)?;
        Ok(Self {
            device,
            registers,
            has_edid,
            count,
            descriptions,
            changes,
            is_changed: false,
            images: [const { None }; MAX_SCREENS],
            cursor: Cursor {
                // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
                // la usa.
                memory: unsafe { Registers::new(memory.start, memory.length) },
                spot: None,
                position: None,
            },
            owner: None,
            control,
        })
    }

    fn handle(
        &mut self,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let client = request.client;
        let decoded = Request::decode(request.kind, &buffer[..request.length]);
        if let Some(Request::Describe(screen)) = decoded {
            let Some(description) = self.descriptions[..self.count].get(screen as usize) else {
                return Ok(Reply::new(reply::REFUSED));
            };
            buffer[..Description::LENGTH].copy_from_slice(&description.encode());
            return Ok(Reply {
                length: Description::LENGTH,
                ..Reply::new(reply::DESCRIPTION)
            });
        }
        if self
            .owner
            .as_ref()
            .is_some_and(|(owner, _)| *owner != client)
        {
            return Ok(Reply::new(reply::BUSY));
        }
        if decoded == Some(Request::Open) {
            return Ok(self.open(client));
        }
        let (Some(request), Some(_), [memory, ..]) = (decoded, &self.owner, request.handles) else {
            return Ok(Reply::new(reply::REFUSED));
        };
        let memory = memory.map(SharedMemory);
        let is_done = match (request, memory) {
            (Request::Attach { screen, size }, Some(memory)) => {
                self.attach(screen, size, &memory)?
            }
            (Request::Detach(screen), None) => self.detach(screen)?,
            (Request::Show { screen, area }, None) => self.show(screen, area)?,
            (Request::SetCursor { x, y }, Some(memory)) => self.set_cursor([x, y], &memory)?,
            (Request::MoveCursor { screen, x, y }, None) => self.move_cursor([screen, x, y])?,
            (Request::HideCursor, None) => {
                self.hide_cursor()?;
                true
            }
            _ => false,
        };
        Ok(Reply::new(if is_done {
            reply::DONE
        } else {
            reply::REFUSED
        }))
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        if self.owner.take_if(|(owner, _)| *owner == client).is_some() {
            self.hide_cursor()?;
            self.cursor.spot = None;
            for screen in 0..MAX_SCREENS as u32 {
                self.detach(screen)?;
            }
        }
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [&self.changes.0].into_iter()
    }

    fn signaled(&mut self, _: usize) {
        self.is_changed = true;
    }

    fn update(&mut self) -> Result<(), Error> {
        const SCREENS_CHANGED: u32 = 1;
        if !core::mem::take(&mut self.is_changed)
            || self.registers.read::<u32>(CHANGES) & SCREENS_CHANGED == 0
        {
            return Ok(());
        }
        // Prima si azzera: un cambiamento durante la lettura provoca un altro avviso.
        self.registers.write(CLEAR_CHANGES, SCREENS_CHANGED);
        self.descriptions = self.device.describe(self.count, self.has_edid)?;
        if let Some((_, event)) = &self.owner {
            event.signal()?;
        }
        Ok(())
    }
}

impl ScreenDriver {
    /// Una nuova richiesta dello stesso client gli restituisce un nuovo evento, e il precedente non serve più.
    fn open(&mut self, client: usize) -> Reply {
        let event = Event::new().and_then(|event| {
            let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
            Ok((event, copy))
        });
        let Ok((event, copy)) = event else {
            return Reply::new(reply::REFUSED);
        };
        self.owner = Some((client, event));
        Reply {
            handles: [Some(copy), None, None, None],
            ..Reply::new(reply::OPENED)
        }
    }

    /// Restituisce `false` se la richiesta va rifiutata, come le funzioni successive.
    fn attach(&mut self, screen: u32, size: Size, memory: &SharedMemory) -> Result<bool, Error> {
        let index = screen as usize;
        let (Some(length), true) = (size.length(), index < self.count) else {
            return Ok(false);
        };
        // Renderla accessibile per un momento ne rivela la lunghezza. La scheda va protetta da
        // richieste oltre la memoria.
        let available = memory.map(false).map(|mapping| mapping.length());
        let Some(available) = available.ok().filter(|available| *available >= length) else {
            return Ok(false);
        };
        let address = match self.control.attach(memory) {
            Ok(address) => address,
            Err(CallError::Closed) => return Err(CallError::Closed.into()),
            // Già in uso, oppure memoria del driver esaurita.
            Err(_) => return Ok(false),
        };
        // Un numero diverso da quello dell'immagine attuale, che resta visibile fino alla sostituzione.
        let first = CURSOR + 1 + 2 * screen;
        let old = self.images[index].take();
        let number = match &old {
            Some(old) if old.number == first => first + 1,
            _ => first,
        };
        let mut blocks = [Block::default(); MAX_BLOCKS];
        let blocks = find_blocks(&self.control, address, [length, available], &mut blocks)?;
        if !self.device.create(number, size, Format::Opaque, blocks)? {
            self.images[index] = old;
            self.control.detach(address)?;
            return Ok(false);
        }
        self.images[index] = Some(Image {
            number,
            size,
            address,
        });
        let whole = Area {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        };
        self.device.read(number, size.width, whole)?;
        self.device.select(screen, Some((number, size)))?;
        self.device.update(number, whole)?;
        if let Some(old) = old {
            self.release(&old)?;
        }
        Ok(true)
    }

    fn release(&mut self, image: &Image) -> Result<(), Error> {
        self.device.delete(image.number)?;
        Ok(self.control.detach(image.address)?)
    }

    fn detach(&mut self, screen: u32) -> Result<bool, Error> {
        let image = self.images.get_mut(screen as usize);
        let Some(image) = image.and_then(Option::take) else {
            return Ok(false);
        };
        if self
            .cursor
            .position
            .is_some_and(|[used, ..]| used == screen)
        {
            self.hide_cursor()?;
        }
        self.device.select(screen, None)?;
        self.release(&image)?;
        Ok(true)
    }

    fn image(&self, screen: u32) -> Option<&Image> {
        self.images.get(screen as usize)?.as_ref()
    }

    fn show(&mut self, screen: u32, area: Area) -> Result<bool, Error> {
        let Some(image) = self.image(screen).filter(|image| image.size.contains(area)) else {
            return Ok(false);
        };
        let (number, width) = (image.number, image.size.width);
        self.device.read(number, width, area)?;
        self.device.update(number, area)?;
        Ok(true)
    }

    fn set_cursor(&mut self, spot: [u32; 2], memory: &SharedMemory) -> Result<bool, Error> {
        let Ok(mapping) = memory.map(false) else {
            return Ok(false);
        };
        if mapping.length() < CURSOR_LENGTH || spot.iter().any(|side| *side >= CURSOR_SIDE) {
            return Ok(false);
        }
        let mut row = [0; 256];
        for offset in (0..CURSOR_LENGTH).step_by(row.len()) {
            mapping.read(offset, &mut row);
            self.cursor.memory.write_bytes(offset, &row);
        }
        let whole = Area {
            x: 0,
            y: 0,
            width: CURSOR_SIDE,
            height: CURSOR_SIDE,
        };
        self.device.read(CURSOR, CURSOR_SIDE, whole)?;
        self.cursor.spot = Some(spot);
        if let Some(position) = self.cursor.position {
            self.device.set_cursor(position, CURSOR, spot)?;
        }
        Ok(true)
    }

    fn move_cursor(&mut self, position: [u32; 3]) -> Result<bool, Error> {
        let [screen, x, y] = position;
        let point = Area {
            x,
            y,
            width: 1,
            height: 1,
        };
        let is_inside = |image: &Image| image.size.contains(point);
        let (Some(spot), true) = (self.cursor.spot, self.image(screen).is_some_and(is_inside))
        else {
            return Ok(false);
        };
        if self.cursor.position.is_some_and(|[old, ..]| old == screen) {
            self.device.move_cursor(position)?;
        } else {
            self.hide_cursor()?;
            self.device.set_cursor(position, CURSOR, spot)?;
        }
        self.cursor.position = Some(position);
        Ok(true)
    }

    fn hide_cursor(&mut self) -> Result<(), Error> {
        if let Some(position) = self.cursor.position.take() {
            self.device.set_cursor(position, 0, [0; 2])?;
        }
        Ok(())
    }
}

/// Parti contigue dei primi `length` byte di una memoria collegata, lunga `available`.
fn find_blocks<'a>(
    control: &Control,
    address: u64,
    [length, available]: [usize; 2],
    blocks: &'a mut [Block; MAX_BLOCKS],
) -> Result<&'a [Block], Error> {
    let step = if available as u64 <= CONTIGUOUS_MEMORY {
        available
    } else {
        MEMORY_BLOCK as usize
    };
    let mut count = 0;
    for start in (0..length).step_by(step) {
        blocks[count] = Block {
            address: control.memory_address(address, start)?,
            length: step.min(length - start) as u32,
        };
        count += 1;
    }
    Ok(&blocks[..count])
}
