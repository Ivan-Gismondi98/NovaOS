//! Caricamento del programma e preparazione del suo stack.

use alloc::vec;
use alloc::vec::Vec;
use core::arch::x86_64::__cpuid;

use nova_linux_abi::{Auxiliary, Executable, PAGE, ProgramError, Start};
use nova_program::files::{self, Folder, Options};
use nova_rt::{PLACED_END, PLACED_START};

use crate::calls::{self, Linux};
use crate::memory::{Memory, READ_WRITE};
use crate::startup::Environment;
use crate::streams::Streams;

/// Memoria per i contenuti dei file.
const TRANSFER: usize = 64 * 1024;
/// Più piccolo che su Linux, dove cresce con l'uso: qui le pagine sono subito occupate.
pub(crate) const STACK: u64 = 1 << 20;
/// Da qui iniziano i programmi che si possono spostare...
const MOVABLE_START: u64 = 0x4_0000_0000;
/// ...fino a un numero casuale di pagine dopo. Vale anche per la fine degli indirizzi disponibili.
const SHIFT_PAGES: u64 = 1 << 20;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Refusal {
    NotFound,
    /// Il file c'è, ma non si legge.
    Unreadable,
    Program(ProgramError),
    /// Richiede librerie dinamiche.
    Dynamic,
    Memory,
    Arguments,
    /// Il processore non offre numeri casuali, da cui dipendono le difese del programma.
    NoRandom,
}

impl Refusal {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::NotFound => "programma non trovato",
            Self::Unreadable => "programma non leggibile",
            Self::Program(ProgramError::Format) => "non è un programma per Linux x86-64",
            Self::Program(ProgramError::WritableCode) => {
                "il programma ha memoria scrivibile ed eseguibile insieme, non permessa"
            }
            Self::Program(ProgramError::Address) => "indirizzi del programma non disponibili",
            Self::Dynamic => "le librerie dinamiche non sono ancora supportate",
            Self::Memory => "memoria insufficiente",
            Self::Arguments => "argomenti troppo lunghi",
            Self::NoRandom => "numeri casuali non disponibili",
        }
    }
}

/// Dove inizia il programma.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub(crate) address: u64,
    pub(crate) stack: u64,
}

/// In caso di errore restituisce i flussi, con cui avvisare l'utente.
pub(crate) fn load(environment: Environment) -> Result<(Linux, Entry), (Refusal, Streams)> {
    let Environment {
        mut arguments,
        variables,
        folders,
        streams,
    } = environment;
    if arguments.len() < 2 {
        return Err((Refusal::NotFound, streams));
    }
    arguments.remove(0);
    match prepare(&arguments, &variables, folders) {
        Ok((memory, entry)) => Ok((Linux::new(memory, streams), entry)),
        Err(refusal) => Err((refusal, streams)),
    }
}

fn random<const N: usize>() -> Result<[u8; N], Refusal> {
    let mut value = [0; N];
    nova_rt::random(&mut value).map_err(|_| Refusal::NoRandom)?;
    Ok(value)
}

fn random_shift() -> Result<u64, Refusal> {
    Ok(u64::from_le_bytes(random()?) % SHIFT_PAGES * PAGE)
}

fn prepare(
    arguments: &[Vec<u8>],
    variables: &[Vec<u8>],
    folders: Vec<(Vec<u8>, nova_rt::ipc::Channel)>,
) -> Result<(Memory, Entry), Refusal> {
    let path = &arguments[0];
    let mut file = File::open(path, folders)?;
    let mut head = vec![0; Executable::HEAD.min(file.length as usize)];
    file.read(0, &mut head)?;
    let program = Executable::parse(&head, file.length, PLACED_START..MOVABLE_START)
        .map_err(Refusal::Program)?;
    if program.interpreter.is_some() {
        return Err(Refusal::Dynamic);
    }

    let mut memory = Memory::new(PLACED_END - random_shift()?);
    let shift = if program.is_movable {
        MOVABLE_START + random_shift()?
    } else {
        0
    };
    let mut end = 0;
    for segment in &program.segments {
        let pages = segment.pages();
        let pages = pages.start + shift..pages.end + shift;
        end = pages.end;
        memory
            .add(pages.clone(), READ_WRITE)
            .map_err(|_| Refusal::Memory)?;
        let length = segment.file.end - segment.file.start;
        let target = memory
            .write(segment.address + shift, length)
            .map_err(|_| Refusal::Memory)?;
        file.read(segment.file.start, target)?;
        memory
            .protect(&pages, segment.access)
            .map_err(|_| Refusal::Memory)?;
    }
    memory.start_heap(end);

    let space = memory.areas.find_free(STACK + PAGE);
    let guard = space.map_err(|_| Refusal::Memory)?;
    let stack = guard + PAGE..guard + PAGE + STACK;
    // Senza permessi: chi supera lo stack termina invece di modificare altri dati.
    memory
        .add(guard..stack.start, nova_linux_abi::Access::default())
        .and_then(|()| memory.add(stack.clone(), READ_WRITE))
        .map_err(|_| Refusal::Memory)?;

    let entry = program.entry + shift;
    let (entries, count) = program.entries;
    let auxiliary = [
        (Auxiliary::Entries, entries + shift),
        (Auxiliary::EntrySize, 56),
        (Auxiliary::EntryCount, count),
        (Auxiliary::PageSize, PAGE),
        (Auxiliary::Interpreter, 0),
        (Auxiliary::Entry, entry),
        (Auxiliary::User, calls::USER),
        (Auxiliary::EffectiveUser, calls::USER),
        (Auxiliary::Group, calls::USER),
        (Auxiliary::EffectiveGroup, calls::USER),
        (Auxiliary::Capabilities, u64::from(__cpuid(1).edx)),
        (Auxiliary::ClockTicks, 100),
        (Auxiliary::IsSecure, 0),
    ];
    let start = Start {
        arguments,
        variables,
        file_name: path,
        random: random()?,
        auxiliary: &auxiliary,
    };
    // Come su Linux gli argomenti occupano al massimo un quarto dello stack.
    let (address, content) = start
        .build(stack.end, STACK as usize / 4)
        .map_err(|_| Refusal::Arguments)?;
    memory
        .write(address, content.len() as u64)
        .map_err(|_| Refusal::Memory)?
        .copy_from_slice(&content);
    Ok((
        memory,
        Entry {
            address: entry,
            stack: address,
        },
    ))
}

struct File {
    folder: Folder,
    number: u32,
    length: u64,
}

impl File {
    /// Cerca nella cartella dal percorso più lungo che contiene il file.
    fn open(path: &[u8], folders: Vec<(Vec<u8>, nova_rt::ipc::Channel)>) -> Result<Self, Refusal> {
        let inside = |folder: &[u8]| {
            let rest = path.strip_prefix(folder)?;
            match rest.strip_prefix(b"/") {
                Some(rest) => Some(rest),
                // La radice finisce già con `/`.
                None => (folder == b"/").then_some(rest),
            }
        };
        let found = folders
            .into_iter()
            .filter_map(|(folder, channel)| Some((inside(&folder)?, channel)))
            .min_by_key(|(rest, _)| rest.len());
        let (path, channel) = found.ok_or(Refusal::NotFound)?;
        let mut folder = Folder::new(channel, TRANSFER).map_err(|_| Refusal::Unreadable)?;
        let (number, info) = folder
            .open(Options::READ, path)
            .map_err(|error| match error {
                files::Error::Refused(files::Refusal::File(files::FileError::NotFound)) => {
                    Refusal::NotFound
                }
                _ => Refusal::Unreadable,
            })?;
        Ok(Self {
            folder,
            number,
            length: info.length,
        })
    }

    fn read(&mut self, start: u64, target: &mut [u8]) -> Result<(), Refusal> {
        let mut position = 0;
        while position < target.len() {
            let rest = &mut target[position..];
            match self.folder.read(self.number, start + position as u64, rest) {
                Ok(count) if count > 0 => position += count,
                _ => return Err(Refusal::Unreadable),
            }
        }
        Ok(())
    }
}
