//! Interrupt dei dispositivi: la parte del controller che ne riceve i messaggi (ITS).
//!
//! Un dispositivo invia un interrupt scrivendo un numero a un indirizzo. Il controller riconosce chi scrive e cerca in
//! tabelle proprie, in memoria, quale interrupt generare e su quale processore: un dispositivo può quindi generare solo
//! quelli collegati a lui. Il kernel non scrive nelle tabelle: le affida al controller all'inizio e le cambia con
//! comandi, in una coda.

use core::hint;

use super::{interrupts, processors, write_back};
use crate::{
    DEVICE_INTERRUPTS, InterruptError, InterruptMessage, Lock, MAX_PROCESSORS, MessageMemory,
};

/// Primo interrupt che un dispositivo può generare con un messaggio.
pub(super) const FIRST: u32 = 8192;
/// Bit dei numeri usati, da zero a due volte [`FIRST`]: il minimo che il controller accetta.
const NUMBER_BITS: u64 = 14;

const BLOCK: u64 = 64 * 1024;
/// Parti del primo blocco di memoria: coda dei comandi, impostazioni degli interrupt, interrupt di ogni dispositivo.
const QUEUE_LENGTH: u64 = 4096;
const SETTINGS: u64 = QUEUE_LENGTH;
const LINKS: u64 = SETTINGS + 8192;
/// Per ogni dispositivo: [`DEVICE_INTERRUPTS`] voci, al massimo da 16 byte.
const LINKS_LENGTH: u64 = 16 * DEVICE_INTERRUPTS as u64;
const _: () = assert!(LINKS + LINKS_LENGTH * DEVICE_INTERRUPTS as u64 <= BLOCK);
const _: () = assert!(DEVICE_INTERRUPTS.is_power_of_two() && LINKS_LENGTH.is_multiple_of(256));

/// Registri, come scostamento in byte.
mod register {
    pub(super) const CONTROL: u64 = 0x0000;
    pub(super) const KIND: u64 = 0x0008;
    pub(super) const QUEUE: u64 = 0x0080;
    pub(super) const WRITTEN: u64 = 0x0088;
    pub(super) const READ: u64 = 0x0090;
    pub(super) const TABLES: u64 = 0x0100;
    /// Dove scrivono i dispositivi.
    pub(super) const MESSAGE: u64 = 0x1_0040;
}

/// Registri di ogni processore, vedere `interrupts.rs`.
mod own {
    pub(super) const CONTROL: u64 = 0x0000;
    pub(super) const KIND: u64 = 0x0008;
    pub(super) const SETTINGS: u64 = 0x0070;
    pub(super) const WAITING: u64 = 0x0078;
}

const VALID: u64 = 1 << 63;
const MAX_POLLS: u32 = 1_000_000;

struct Unit {
    /// Indirizzo virtuale dei registri.
    registers: u64,
    message: u64,
    memory: MessageMemory,
    /// Inizio, nella memoria, degli interrupt in attesa di ogni processore.
    waiting: u64,
    /// Posizione del prossimo comando nella coda.
    next: u64,
    /// Numeri che la tabella dei dispositivi può contenere.
    devices: u64,
    /// Il controller indica i processori con l'indirizzo dei loro registri, non con un numero.
    uses_addresses: bool,
    /// Come il controller indica ogni processore pronto a ricevere interrupt.
    targets: [Option<u64>; MAX_PROCESSORS],
    /// Dispositivo di ogni interrupt, e di ogni parte della memoria a [`LINKS`].
    interrupts: [Option<u32>; DEVICE_INTERRUPTS],
    links: [Option<u32>; DEVICE_INTERRUPTS],
}

static UNIT: Lock<Option<Unit>> = Lock::new(None);

/// Tabella descritta da uno dei registri a [`register::TABLES`].
struct TableKind {
    register: u64,
    kind: u64,
    entry: u64,
}

/// # Safety
///
/// `registers` deve essere l'indirizzo virtuale dei registri del controller, mappati per sempre.
unsafe fn tables(registers: u64) -> impl Iterator<Item = TableKind> {
    (0..8).map(move |index| {
        let register = registers + register::TABLES + 8 * index;
        // SAFETY: garantito da chi chiama.
        let value = unsafe { read_long(register) };
        TableKind {
            register,
            kind: value >> 56 & 0b111,
            entry: (value >> 48 & 0x1f) + 1,
        }
    })
}

const DEVICES: u64 = 1;
const TARGETS: u64 = 4;

/// Blocchi di memoria per la tabella dei dispositivi. Un dispositivo PCI ha un numero di 16 bit; la tabella può avere al
/// massimo 256 pagine da 4 KiB.
fn device_blocks(kind: u64, entry: u64) -> u64 {
    let bits = (kind >> 13 & 0x1f) + 1;
    let length = (entry << bits.min(16)).min(256 * 4096);
    length.div_ceil(BLOCK)
}

/// Memoria da passare a [`init_messages`], in byte: un multiplo di 64 KiB, allineato a 64 KiB.
///
/// # Safety
///
/// `registers` deve essere l'indirizzo virtuale dei registri del controller indicato dal firmware, mappati per sempre in
/// scrittura e senza cache.
pub unsafe fn message_memory(registers: u64, processors: usize) -> Result<u64, InterruptError> {
    // SAFETY: garantito da chi chiama.
    let (kind, mut tables) = unsafe {
        let kind = read_long(registers + register::KIND);
        (kind, tables(registers))
    };
    let devices = tables.find(|table| table.kind == DEVICES);
    let devices = devices.ok_or(InterruptError::Unsupported)?;
    // Il primo blocco, la tabella dei processori, quella dei dispositivi e gli interrupt in attesa di ogni processore.
    Ok((2 + device_blocks(kind, devices.entry) + processors as u64) * BLOCK)
}

/// Accende il controller. Da qui in poi [`connect_device`] può riuscire.
///
/// # Safety
///
/// Come per [`message_memory`], che deve aver indicato la lunghezza di `memory`: azzerata e affidata per sempre al
/// controller. `physical` è l'indirizzo fisico dei registri. Va chiamata una sola volta, dopo
/// [`super::init_interrupts`] e prima di preparare altri processori.
pub unsafe fn init_messages(
    registers: u64,
    physical: u64,
    memory: MessageMemory,
) -> Result<(), InterruptError> {
    const PHYSICAL_INTERRUPTS: u64 = 1;
    const ENABLED: u32 = 1;
    const QUIET: u32 = 1 << 31;
    // Il controller può non leggere dalla cache: ciò che trova in memoria dev'essere aggiornato.
    write_settings(&memory);
    write_back(memory.start as *const u8, memory.length as usize);
    // SAFETY: garantito da chi chiama. Il controller usa soltanto la memoria indicata, che è sua.
    let unit = unsafe {
        let kind = read_long(registers + register::KIND);
        if kind & PHYSICAL_INTERRUPTS == 0 || (kind >> 4 & 0xf) + 1 > 16 {
            return Err(InterruptError::Unsupported);
        }
        interrupts::write(registers + register::CONTROL, 0);
        interrupts::poll(|| interrupts::read(registers + register::CONTROL) & QUIET != 0)?;

        let (mut devices, mut waiting) = (0, 0);
        for table in tables(registers) {
            let (start, blocks) = match table.kind {
                DEVICES => (2, device_blocks(kind, table.entry)),
                TARGETS => (1, 1),
                _ => {
                    write_long(table.register, 0);
                    continue;
                }
            };
            let length = set_table(table.register, memory.physical + start * BLOCK, blocks)?;
            if table.kind == DEVICES {
                devices = length / table.entry;
                waiting = 2 * BLOCK + length;
            }
        }
        // Una pagina di comandi.
        set_shared(registers + register::QUEUE, VALID | memory.physical, 59)?;
        write_long(registers + register::WRITTEN, 0);
        interrupts::write(registers + register::CONTROL, ENABLED);
        Unit {
            registers,
            message: physical + register::MESSAGE,
            memory,
            waiting,
            next: 0,
            devices,
            uses_addresses: kind >> 19 & 1 != 0,
            targets: [None; MAX_PROCESSORS],
            interrupts: [None; DEVICE_INTERRUPTS],
            links: [None; DEVICE_INTERRUPTS],
        }
    };
    *UNIT.lock() = Some(unit);
    let result = init_processor();
    if result.is_err() {
        *UNIT.lock() = None;
    }
    result
}

/// Interrupt accesi: solo quelli che il kernel può assegnare.
fn write_settings(memory: &MessageMemory) {
    const PRIORITY: u8 = 0x80;
    const RESERVED: u8 = 1 << 1;
    const ENABLED: u8 = 1;
    let start = (memory.start + SETTINGS) as *mut u8;
    for index in 0..FIRST as usize {
        let enabled = if index < DEVICE_INTERRUPTS {
            ENABLED
        } else {
            0
        };
        // SAFETY: la parte delle impostazioni ha un byte per ogni interrupt. Il controller non la usa ancora.
        unsafe { start.add(index).write(PRIORITY | RESERVED | enabled) };
    }
}

/// Affida una tabella al controller, con pagine della misura che accetta. Restituisce la lunghezza in byte.
///
/// # Safety
///
/// `register` deve descrivere una tabella, e i blocchi da `physical` devono essere del controller.
unsafe fn set_table(register: u64, physical: u64, blocks: u64) -> Result<u64, InterruptError> {
    for (value, page) in [(0, 4096), (1, 16 * 1024), (2, BLOCK)] {
        let pages = blocks * BLOCK / page;
        if pages > 256 {
            continue;
        }
        // SAFETY: garantito da chi chiama.
        let written =
            unsafe { set_shared(register, VALID | physical | value << 8 | (pages - 1), 59)? };
        if written >> 8 & 0b11 == value {
            return Ok(blocks * BLOCK);
        }
        // SAFETY: come sopra. La misura non è accettata: la tabella resta spenta.
        unsafe { write_long(register, 0) };
    }
    Err(InterruptError::Unsupported)
}

/// Scrive in un registro un indirizzo di memoria, condivisa con la cache dei processori se il controller può farlo.
/// `cache` è la posizione del campo che lo indica. Restituisce il valore accettato.
///
/// # Safety
///
/// Il registro deve contenere un indirizzo e i due campi, e la memoria deve essere del controller.
unsafe fn set_shared(register: u64, value: u64, cache: u32) -> Result<u64, InterruptError> {
    const SHARED: u64 = 1 << 10;
    const SHARING: u64 = 0b11 << 10;
    const WRITE_BACK: u64 = 7;
    const UNCACHED: u64 = 1;
    // SAFETY: garantito da chi chiama.
    let written = unsafe {
        write_long(register, value | SHARED | WRITE_BACK << cache);
        let mut written = read_long(register);
        if written & SHARING == 0 {
            write_long(register, value | UNCACHED << cache);
            written = read_long(register);
        }
        written
    };
    // L'indirizzo dev'essere rimasto quello.
    const ADDRESS: u64 = 0xffff_ffff_0000;
    if written & ADDRESS != value & ADDRESS {
        return Err(InterruptError::Unsupported);
    }
    Ok(written)
}

/// Permette al processore corrente di ricevere gli interrupt dei dispositivi. Senza controller non fa nulla.
pub(super) fn init_processor() -> Result<(), InterruptError> {
    const HAS_MESSAGES: u64 = 1;
    const ENABLED: u32 = 1;
    const ZEROED: u64 = 1 << 62;
    let mut unit = UNIT.lock();
    let Some(unit) = unit.as_mut() else {
        return Ok(());
    };
    let index = processors::processor_index();
    let (own, physical) = interrupts::own_area()?;
    let waiting = unit.waiting + index as u64 * BLOCK;
    // SAFETY: i registri sono quelli di questo processore. La memoria è del controller, e ogni processore ne ha una parte.
    let kind = unsafe {
        let kind = read_long(own + own::KIND);
        // Se il firmware li ha già accesi, il controller usa una memoria che il kernel non conosce.
        let is_enabled = interrupts::read(own + own::CONTROL) & ENABLED != 0;
        let has_part = waiting + BLOCK <= unit.memory.length;
        if kind & HAS_MESSAGES == 0 || is_enabled || !has_part {
            return Err(InterruptError::Unsupported);
        }
        let settings = (unit.memory.physical + SETTINGS) | (NUMBER_BITS - 1);
        set_shared(own + own::SETTINGS, settings, 7)?;
        set_shared(
            own + own::WAITING,
            (unit.memory.physical + waiting) | ZEROED,
            7,
        )?;
        let control = interrupts::read(own + own::CONTROL);
        interrupts::write(own + own::CONTROL, control | ENABLED);
        kind
    };
    let target = if unit.uses_addresses {
        physical
    } else {
        (kind >> 8 & 0xffff) << 16
    };
    unit.run(&[
        [command::ADD_TARGET, 0, VALID | target | index as u64, 0],
        [command::REREAD_ALL, 0, index as u64, 0],
        [command::WAIT, 0, target, 0],
    ])?;
    unit.targets[index] = Some(target);
    Ok(())
}

mod command {
    pub(super) const WAIT: u64 = 0x05;
    pub(super) const SET_DEVICE: u64 = 0x08;
    pub(super) const ADD_TARGET: u64 = 0x09;
    pub(super) const CONNECT: u64 = 0x0a;
    pub(super) const REREAD_ALL: u64 = 0x0d;
    pub(super) const DISCONNECT: u64 = 0x0f;
}

impl Unit {
    /// Fa eseguire i comandi e ne attende la fine.
    fn run(&mut self, commands: &[[u64; 4]]) -> Result<(), InterruptError> {
        const LENGTH: u64 = 32;
        const STALLED: u64 = 1;
        for command in commands {
            let place = (self.memory.start + self.next) as *mut u64;
            for (index, word) in command.iter().enumerate() {
                // SAFETY: il posto è nella coda. Il controller ha già letto i comandi precedenti, vedere sotto, e non
                // legge questo finché non cambia il registro.
                unsafe { place.add(index).write_volatile(word.to_le()) };
            }
            write_back(place.cast(), LENGTH as usize);
            self.next = (self.next + LENGTH) % QUEUE_LENGTH;
        }
        // SAFETY: i registri sono del controller; i comandi fino a `next` sono completi.
        unsafe {
            write_long(self.registers + register::WRITTEN, self.next);
            for _ in 0..MAX_POLLS {
                let read = read_long(self.registers + register::READ);
                if read & STALLED != 0 {
                    break;
                }
                if read == self.next {
                    return Ok(());
                }
                hint::spin_loop();
            }
        }
        Err(InterruptError::Unsupported)
    }

    /// Processore che riceverà un interrupt: quello corrente, se può.
    fn target(&self) -> Option<(u64, u64)> {
        let current = processors::processor_index();
        let mut candidates = core::iter::once(current).chain(0..MAX_PROCESSORS);
        candidates.find_map(|index| Some((index as u64, self.targets[index]?)))
    }

    /// Parte della memoria a [`LINKS`] di un dispositivo, preparata se è il suo primo interrupt.
    fn link(&mut self, device: u32) -> Option<()> {
        if self.links.contains(&Some(device)) {
            return Some(());
        }
        let place = self.links.iter().position(Option::is_none)?;
        let offset = LINKS + place as u64 * LINKS_LENGTH;
        let start = (self.memory.start + offset) as *mut u8;
        // SAFETY: nessun dispositivo usa questa parte, e il controller ha confermato di averla lasciata. Dev'essere
        // azzerata prima di ogni uso.
        unsafe { start.write_bytes(0, LINKS_LENGTH as usize) };
        write_back(start, LINKS_LENGTH as usize);
        let bits = u64::from(DEVICE_INTERRUPTS.trailing_zeros());
        let set = [
            command::SET_DEVICE | u64::from(device) << 32,
            bits - 1,
            VALID | (self.memory.physical + offset),
            0,
        ];
        self.run(&[set]).ok()?;
        self.links[place] = Some(device);
        Some(())
    }

    /// Toglie l'interrupt al suo dispositivo, anche se non è ancora stato consegnato.
    fn disconnect(&mut self, index: usize) {
        let Some(device) = self.interrupts[index].take() else {
            return;
        };
        let name = u64::from(device) << 32;
        let target = self.target().map_or(0, |(_, target)| target);
        let result = self.run(&[
            [command::DISCONNECT | name, index as u64, 0, 0],
            [command::WAIT, 0, target, 0],
        ]);
        if result.is_err() || self.interrupts.contains(&Some(device)) {
            // Se il controller non risponde, la memoria resta sua.
            return;
        }
        if self.run(&[[command::SET_DEVICE | name, 0, 0, 0]]).is_ok()
            && let Some(link) = self.links.iter_mut().find(|link| **link == Some(device))
        {
            *link = None;
        }
    }

    fn connect(&mut self, index: usize, device: u32) -> Option<InterruptMessage> {
        if u64::from(device) >= self.devices {
            return None;
        }
        self.disconnect(index);
        let (number, target) = self.target()?;
        self.link(device)?;
        self.interrupts[index] = Some(device);
        let connect = [
            command::CONNECT | u64::from(device) << 32,
            index as u64 | (u64::from(FIRST) + index as u64) << 32,
            number,
            0,
        ];
        if self.run(&[connect, [command::WAIT, 0, target, 0]]).is_err() {
            self.disconnect(index);
            return None;
        }
        Some(InterruptMessage {
            address: self.message,
            value: index as u32,
        })
    }
}

/// Messaggio con cui un dispositivo genera [`crate::Interrupt::Device`] sul processore corrente. `device` è il numero con
/// cui il controller lo riconosce. `None` se il controller manca o non può riceverlo.
///
/// # Panics
///
/// Se `index` non è minore di [`DEVICE_INTERRUPTS`].
#[must_use]
pub fn connect_device(index: usize, device: u32) -> Option<InterruptMessage> {
    assert!(index < DEVICE_INTERRUPTS, "interrupt inesistente");
    UNIT.lock().as_mut()?.connect(index, device)
}

/// Annulla [`connect_device`]: da ora il messaggio del dispositivo non ha effetto.
///
/// # Panics
///
/// Come [`connect_device`].
pub fn disconnect_device(index: usize) {
    assert!(index < DEVICE_INTERRUPTS, "interrupt inesistente");
    if let Some(unit) = UNIT.lock().as_mut() {
        unit.disconnect(index);
    }
}

/// # Safety
///
/// `address` deve essere un registro mappato, da 64 bit.
unsafe fn read_long(address: u64) -> u64 {
    // SAFETY: garantito da chi chiama.
    unsafe { (address as *const u64).read_volatile() }
}

/// # Safety
///
/// Come [`read_long`], e il registro deve comandare solo il controller.
unsafe fn write_long(address: u64, value: u64) {
    // SAFETY: garantito da chi chiama.
    unsafe { (address as *mut u64).write_volatile(value) };
}
