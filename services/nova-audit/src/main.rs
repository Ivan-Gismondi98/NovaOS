//! Registro locale delle operazioni: unico programma che può scrivere nella sua cartella.
//!
//! Risponde solo quando l'operazione è sul disco. Chi la segnala non può leggere il registro né
//! scegliere con quale nome comparirvi. Chi legge, su richiesta di un amministratore, non può scrivere.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use core::arch::naked_asm;

use nova_audit_log::{
    Cursor, Event, File, Journal, LINES, MAX_LINES, OPEN, OPENED, PROTOCOL, READ, READERS, RECORD,
    RECORDED, REFUSED, Refusal, Store,
};
use nova_program::files::{Access, Error, FileError, Folder, Options, Refusal as FileRefusal};
use nova_rt::heap::Heap;
use nova_rt::ipc::Channel;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

#[global_allocator]
static HEAP: Heap = Heap::new();

const CURRENT: &[u8] = b"operazioni.txt";
const PREVIOUS: &[u8] = b"operazioni-precedenti.txt";
/// Memoria per i contenuti dei file: ogni trasferimento è molto più piccolo.
const TRANSFER: usize = 4096;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Audit>(manager)
}

struct Files {
    folder: Folder,
    /// Ultimo file aperto, che di solito è quello in uso.
    open: Option<(File, u32)>,
}

impl Files {
    fn close(&mut self) -> Result<(), Error> {
        match self.open.take() {
            Some((_, number)) => self.folder.close(number),
            None => Ok(()),
        }
    }

    /// Numero e lunghezza del file. Quello in uso si crea se non esiste.
    fn open(&mut self, file: File) -> Result<(u32, u64), Error> {
        if let Some((open, number)) = self.open
            && open == file
        {
            return Ok((number, self.folder.info(number)?.length));
        }
        self.close()?;
        let (options, path) = match file {
            File::Current => (
                Options {
                    access: Access::ALL,
                    create: true,
                    append: true,
                    ..Options::READ
                },
                CURRENT,
            ),
            File::Previous => (Options::READ, PREVIOUS),
        };
        let (number, info) = self.folder.open(options, path)?;
        self.open = Some((file, number));
        Ok((number, info.length))
    }
}

impl Store for Files {
    type Error = Error;

    fn length(&mut self, file: File) -> Result<u64, Error> {
        match self.open(file) {
            Ok((_, length)) => Ok(length),
            Err(Error::Refused(FileRefusal::File(FileError::NotFound))) => Ok(0),
            Err(error) => Err(error),
        }
    }

    fn read(&mut self, file: File, position: u64, target: &mut [u8]) -> Result<(), Error> {
        let (number, _) = self.open(file)?;
        let mut done = 0;
        while done < target.len() {
            let position = position + done as u64;
            match self.folder.read(number, position, &mut target[done..])? {
                // Il file si è accorciato, ma nessun altro può modificarlo.
                0 => return Err(Error::Refused(FileError::Damaged.into())),
                count => done += count,
            }
        }
        Ok(())
    }

    fn append(&mut self, line: &[u8]) -> Result<(), Error> {
        let (number, _) = self.open(File::Current)?;
        let mut done = 0;
        while done < line.len() {
            // La posizione non conta: si scrive sempre in fondo.
            match self.folder.write(number, 0, &line[done..])? {
                0 => return Err(Error::Refused(FileError::Full.into())),
                count => done += count,
            }
        }
        self.folder.sync()
    }

    fn truncate(&mut self, length: u64) -> Result<(), Error> {
        let (number, _) = self.open(File::Current)?;
        self.folder.set_length(number, length)?;
        self.folder.sync()
    }

    fn rotate(&mut self) -> Result<(), Error> {
        self.close()?;
        self.folder.rename(CURRENT, PREVIOUS)?;
        self.folder.sync()
    }
}

struct Audit(Journal<Files>);

enum Client {
    /// Segnala operazioni, e compare nel registro con questo nome.
    Writer(String),
    Reader(Cursor),
}

impl Service for Audit {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = Error;

    fn start(_: &mut Manager, [folder, ..]: Resources) -> Result<Self, Error> {
        let folder = folder.ok_or(Error::Reply)?;
        let files = Files {
            folder: Folder::new(Channel(folder), TRANSFER)?,
            open: None,
        };
        Journal::open(files).map(Self)
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        Some(Client::Writer(name.into()))
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        client: &mut Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, Error> {
        let name = match client {
            Client::Writer(name) if request.kind == OPEN && name == READERS => {
                return Ok(Reply {
                    share: Some(Client::Reader(Cursor::default())),
                    ..Reply::new(OPENED)
                });
            }
            Client::Writer(name) => name,
            Client::Reader(cursor) => {
                let is_restart = match (request.kind, &buffer[..request.length]) {
                    (READ, [restart @ (0 | 1)]) => *restart == 1,
                    _ => return Ok(refuse(Refusal::Invalid, buffer)),
                };
                if is_restart {
                    *cursor = Cursor::default();
                }
                let length = self.0.read_back(cursor, &mut buffer[..MAX_LINES])?;
                return Ok(Reply {
                    length,
                    ..Reply::new(LINES)
                });
            }
        };
        let event = match request.kind {
            RECORD => Event::decode(&buffer[..request.length]),
            _ => None,
        };
        let result = match event {
            Some(event) => {
                let (now, date) = (nova_rt::now(), nova_rt::date());
                self.0.record(name, &event, now, date)?
            }
            None => Err(Refusal::Invalid),
        };
        Ok(match result {
            Ok(number) => {
                buffer[..8].copy_from_slice(&number.to_le_bytes());
                Reply {
                    length: 8,
                    ..Reply::new(RECORDED)
                }
            }
            Err(refusal) => refuse(refusal, buffer),
        })
    }
}

fn refuse(refusal: Refusal, buffer: &mut [u8; MAX_MESSAGE]) -> Reply<Client> {
    buffer[0] = refusal as u8;
    Reply {
        length: 1,
        ..Reply::new(REFUSED)
    }
}
