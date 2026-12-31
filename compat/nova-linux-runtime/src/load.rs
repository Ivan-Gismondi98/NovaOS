//! Caricamento del programma e preparazione del suo stack.

use alloc::vec;
use alloc::vec::Vec;

use nova_linux_abi::{
    Auxiliary, Errno, Executable, MAX_PATH, Machine, PAGE, ProgramError, Start, absolute,
};
use nova_rt::PLACED_START;

use crate::calls;
use crate::files::{Files, flags};
use crate::memory::{Memory, READ_WRITE};
use crate::shared::PROGRAM_END;

/// Più piccolo che su Linux: una sola richiesta non può superare le pagine concesse al processo, che sono poche
/// in quelli avviati da altri.
pub(crate) const STACK: u64 = 1 << 20;
/// Da qui iniziano i programmi che si possono spostare...
const MOVABLE_START: u64 = 0x4_0000_0000;
/// ...fino a un numero casuale di pagine dopo. Vale anche per la fine degli indirizzi disponibili.
const SHIFT_PAGES: u64 = 1 << 20;

const NOT_FOR_LINUX: &str = match Machine::OWN {
    Machine::X86_64 => "non è un programma per Linux x86-64",
    Machine::Arm64 => "non è un programma per Linux ARM64",
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Refusal {
    NotFound,
    /// Il file c'è, ma non si legge.
    Unreadable,
    Program(ProgramError),
    /// Manca il programma che carica le librerie dinamiche, o non è valido.
    Interpreter,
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
            Self::Program(ProgramError::Format) => NOT_FOR_LINUX,
            Self::Program(ProgramError::WritableCode) => {
                "il programma ha memoria scrivibile ed eseguibile insieme, non permessa"
            }
            Self::Program(ProgramError::Address) => "indirizzi del programma non disponibili",
            Self::Interpreter => "manca il programma che ne carica le librerie dinamiche",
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

fn random<const N: usize>() -> Result<[u8; N], Refusal> {
    let mut value = [0; N];
    nova_rt::random(&mut value).map_err(|_| Refusal::NoRandom)?;
    Ok(value)
}

fn random_shift() -> Result<u64, Refusal> {
    Ok(u64::from_le_bytes(random()?) % SHIFT_PAGES * PAGE)
}

/// Programma che si può eseguire.
pub(crate) struct Image {
    /// Con il descrittore del file, come sotto.
    program: (Executable, u64),
    /// Programma che ne carica le librerie dinamiche. Parte al suo posto.
    interpreter: Option<(Executable, u64)>,
    path: Vec<u8>,
    arguments: Vec<Vec<u8>>,
}

/// Controlla che il programma esista e che si possa eseguire. Uno script indica nella prima riga il programma
/// che lo legge, che ne prende il posto.
pub(crate) fn examine(
    files: &mut Files,
    mut path: Vec<u8>,
    mut arguments: Vec<Vec<u8>>,
) -> Result<Image, Refusal> {
    let (mut file, mut head, mut length) = open(files, &path)?;
    if let Some(rest) = head.strip_prefix(b"#!") {
        let line = rest.split(|byte| *byte == b'\n').next();
        let mut words = line
            .unwrap_or_default()
            .trim_ascii()
            .splitn(2, |byte| *byte == b' ');
        let reader = words.next().unwrap_or_default().to_vec();
        let option = words.next().map(|option| option.trim_ascii().to_vec());
        let start = [Some(reader.clone()), option, Some(path)];
        // Al posto del nome dello script.
        arguments.splice(..arguments.len().min(1), start.into_iter().flatten());
        path = reader;
        files.close(file).map_err(|_| Refusal::Unreadable)?;
        (file, head, length) = open(files, &path)?;
    }
    let result = Executable::parse(&head, length, PLACED_START..MOVABLE_START, Machine::OWN)
        .map_err(Refusal::Program)
        .and_then(|program| {
            let interpreter = find_interpreter(files, &program, file)?;
            Ok((program, interpreter))
        });
    match result {
        Ok((program, interpreter)) => Ok(Image {
            program: (program, file),
            interpreter,
            path,
            arguments,
        }),
        Err(refusal) => {
            files.close(file).map_err(|_| Refusal::Unreadable)?;
            Err(refusal)
        }
    }
}

fn find_interpreter(
    files: &mut Files,
    program: &Executable,
    file: u64,
) -> Result<Option<(Executable, u64)>, Refusal> {
    let Some(name) = &program.interpreter else {
        return Ok(None);
    };
    let length = (name.end - name.start) as usize;
    if length > MAX_PATH {
        return Err(Refusal::Interpreter);
    }
    let mut path = vec![0; length];
    read(files, file, name.start, &mut path)?;
    // Il nome termina con uno zero.
    let path = path.split(|byte| *byte == 0).next().unwrap_or_default();
    let (file, head, length) = open(files, path).map_err(|_| Refusal::Interpreter)?;
    match Executable::parse(&head, length, 0..PROGRAM_END, Machine::OWN) {
        Ok(program) if program.is_movable && program.interpreter.is_none() => {
            Ok(Some((program, file)))
        }
        _ => {
            files.close(file).map_err(|_| Refusal::Unreadable)?;
            Err(Refusal::Interpreter)
        }
    }
}

/// Descrittore, inizio e lunghezza del file.
fn open(files: &mut Files, path: &[u8]) -> Result<(u64, Vec<u8>, u64), Refusal> {
    let path = absolute(&files.paths.current, path);
    let file = files.open(path, flags::CLOSE_ON_EXEC);
    let file = file.map_err(|error| match error {
        Errno::NotFound | Errno::NotDirectory => Refusal::NotFound,
        _ => Refusal::Unreadable,
    })?;
    let info = files.describe(file).map_err(|_| Refusal::Unreadable)?;
    let mut head = vec![0; Executable::HEAD.min(info.length as usize)];
    if let Err(refusal) = read(files, file, 0, &mut head) {
        files.close(file).map_err(|_| Refusal::Unreadable)?;
        return Err(refusal);
    }
    Ok((file, head, info.length))
}

impl Image {
    /// Rinuncia a eseguirlo.
    pub(crate) fn close(self, files: &mut Files) -> Result<(), Errno> {
        if let Some((_, file)) = self.interpreter {
            files.close(file)?;
        }
        files.close(self.program.1)
    }

    /// Mette il programma in memoria, che dev'essere libera, e ne prepara lo stack.
    pub(crate) fn load(
        self,
        variables: &[Vec<u8>],
        files: &mut Files,
    ) -> Result<(Memory, Entry), Refusal> {
        let Self {
            program: (program, file),
            interpreter,
            path,
            arguments,
        } = self;
        files.set_program(&path);
        let mut memory = Memory::new(PROGRAM_END - random_shift()?);
        let shift = if program.is_movable {
            MOVABLE_START + random_shift()?
        } else {
            0
        };
        let end = place(files, &mut memory, &program, file, shift)?;
        memory.start_heap(end);

        let entry = program.entry + shift;
        // Quanto è stato spostato il secondo programma, e il primo indirizzo da eseguire.
        let (base, address) = match interpreter {
            Some((interpreter, file)) => {
                let pages = interpreter.pages().ok_or(Refusal::Interpreter)?;
                let space = memory.areas.find_free(pages.end - pages.start);
                let base = space.map_err(|_| Refusal::Memory)?;
                let base = base.checked_sub(pages.start).ok_or(Refusal::Memory)?;
                place(files, &mut memory, &interpreter, file, base)?;
                (base, interpreter.entry + base)
            }
            None => (0, entry),
        };

        let space = memory.areas.find_free(STACK + PAGE);
        let guard = space.map_err(|_| Refusal::Memory)?;
        let stack = guard + PAGE..guard + PAGE + STACK;
        // Senza permessi: chi supera lo stack termina invece di modificare altri dati.
        memory
            .add(guard..stack.start, nova_linux_abi::Access::default())
            .and_then(|()| memory.add(stack.clone(), READ_WRITE))
            .map_err(|_| Refusal::Memory)?;

        let clock = memory.add_clock().map_err(|_| Refusal::Memory)?;
        let (entries, count) = program.entries;
        let auxiliary = [
            (Auxiliary::Entries, entries + shift),
            (Auxiliary::EntrySize, 56),
            (Auxiliary::EntryCount, count),
            (Auxiliary::PageSize, PAGE),
            (Auxiliary::Interpreter, base),
            (Auxiliary::Entry, entry),
            (Auxiliary::User, calls::USER),
            (Auxiliary::EffectiveUser, calls::USER),
            (Auxiliary::Group, calls::USER),
            (Auxiliary::EffectiveGroup, calls::USER),
            (Auxiliary::Capabilities, calls::arch::capabilities()),
            (Auxiliary::ClockTicks, 100),
            (Auxiliary::IsSecure, 0),
            (Auxiliary::ClockLibrary, clock),
        ];
        let start = Start {
            arguments: &arguments,
            variables,
            file_name: &path,
            random: random()?,
            auxiliary: &auxiliary,
        };
        // Come su Linux gli argomenti occupano al massimo un quarto dello stack.
        let (stack, content) = start
            .build(stack.end, STACK as usize / 4)
            .map_err(|_| Refusal::Arguments)?;
        memory
            .write(stack, content.len() as u64)
            .map_err(|_| Refusal::Memory)?
            .copy_from_slice(&content);
        Ok((memory, Entry { address, stack }))
    }
}

/// Copia le parti del programma, aumentando gli indirizzi di `shift`, e chiude il file. Restituisce la fine
/// dell'ultima.
fn place(
    files: &mut Files,
    memory: &mut Memory,
    program: &Executable,
    file: u64,
    shift: u64,
) -> Result<u64, Refusal> {
    let mut end = 0;
    for segment in &program.segments {
        let pages = segment.pages();
        let pages = pages.start + shift..pages.end + shift;
        end = pages.end;
        let (address, start) = (segment.address + shift, segment.file.start);
        let access = segment.access;
        if !access.write
            && access.read
            && address % PAGE == start % PAGE
            && segment.size == segment.file.end - start
            && let Some(fixed) = files.fixed(file)
        {
            memory
                .show_fixed(&fixed, start - start % PAGE, pages, access)
                .map_err(|_| Refusal::Memory)?;
            continue;
        }
        memory
            .add(pages.clone(), READ_WRITE)
            .map_err(|_| Refusal::Memory)?;
        let length = segment.file.end - segment.file.start;
        let target = memory
            .write(segment.address + shift, length)
            .map_err(|_| Refusal::Memory)?;
        read(files, file, segment.file.start, target)?;
        memory
            .protect(&pages, segment.access)
            .map_err(|_| Refusal::Memory)?;
    }
    files.close(file).map_err(|_| Refusal::Unreadable)?;
    Ok(end)
}

/// Legge tutto, o rinuncia.
fn read(files: &mut Files, file: u64, start: u64, target: &mut [u8]) -> Result<(), Refusal> {
    match files.read_at(file, start, target) {
        Ok(count) if count == target.len() => Ok(()),
        _ => Err(Refusal::Unreadable),
    }
}
