//! Unità AMD-Vi.

use alloc::boxed::Box;

use nova_abi::CallError;
use nova_hal::{InterruptMessage, PAGE_SIZE};
use nova_iommu::amd::{self, control, invalidate, register, status};
use nova_iommu::{Domain, Fault, Format, Tables};

use super::{INTERRUPTS, Layout, Registers, Unit, Unresponsive, wait};
use crate::memory::TablePages;

const _: () = assert!(INTERRUPTS == amd::INTERRUPTS as usize);

pub(super) struct AmdVi {
    registers: Registers,
    tables: TablePages,
    /// Tabella di tutti i dispositivi possibili.
    devices: u64,
    commands: u64,
    /// Prossimo posto libero tra i comandi.
    tail: u64,
    events: u64,
    /// Prossimo evento da leggere.
    head: u64,
    /// Parola in cui l'unità conferma i comandi eseguiti.
    status: u64,
    /// Ultimo valore atteso in `status`.
    sequence: u64,
    /// Dispositivo che usa ogni interrupt.
    sources: Box<[Option<u16>; INTERRUPTS]>,
}

impl AmdVi {
    /// `None` se l'unità manca di una funzione necessaria o se la memoria non basta.
    pub(super) fn new(physical: u64) -> Option<Self> {
        let registers = Registers::map(physical, amd::REGISTERS).ok()?;
        if !amd::is_supported(registers.read64(register::FEATURES)) {
            return None;
        }
        let mut tables = TablePages::new(None, false);
        let mut unit = Self {
            registers,
            devices: tables.allocate_large(amd::DEVICE_TABLE_SIZE)?,
            commands: tables.allocate()?,
            tail: 0,
            events: tables.allocate()?,
            head: 0,
            status: tables.allocate()?,
            sequence: 0,
            sources: Box::new([None; INTERRUPTS]),
            tables,
        };
        // Una voce vuota consentirebbe ogni accesso.
        for source in 0..=u16::MAX {
            let entry = unit.entry(source);
            unit.tables.write(entry + 16, amd::NO_INTERRUPTS);
            unit.set_memory(source, amd::NO_MEMORY);
        }
        Some(unit)
    }

    fn entry(&self, source: u16) -> u64 {
        self.devices + u64::from(source) * amd::DEVICE_ENTRY_SIZE
    }

    /// Cambia la memoria raggiungibile. La prima parola decide tutto e si scrive per ultima.
    fn set_memory(&mut self, source: u16, [low, high]: [u64; 2]) {
        let entry = self.entry(source);
        self.tables.write(entry + 8, high);
        self.tables.write(entry, low);
    }

    /// Esegue i comandi e attende la loro fine.
    fn execute(&mut self, commands: &[[u64; 2]]) -> Result<(), Unresponsive> {
        self.sequence += 1;
        let end = invalidate::then_write(self.sequence, self.status);
        for [low, high] in commands.iter().chain([&end]) {
            self.tables.write(self.commands + self.tail, *low);
            self.tables.write(self.commands + self.tail + 8, *high);
            self.tail = (self.tail + 16) % PAGE_SIZE;
        }
        self.registers.write64(register::COMMANDS_TAIL, self.tail);
        wait(|| self.tables.read(self.status) == self.sequence)
    }

    /// Scrive una voce da 4 byte nella tabella degli interrupt di un dispositivo.
    fn write_interrupt(&mut self, table: u64, number: u16, value: u32) {
        let address = table + u64::from(number) * 4;
        // Le tabelle si leggono e scrivono a coppie di voci, dello stesso dispositivo.
        let (pair, shift) = (address & !7, (address & 4) * 8);
        let others = self.tables.read(pair) & !(u64::from(u32::MAX) << shift);
        self.tables.write(pair, others | u64::from(value) << shift);
    }

    /// Fa ripartire l'elenco degli eventi, che si ferma quando è pieno.
    fn restart_events(&mut self) {
        let active = self.registers.read64(register::CONTROL);
        self.registers
            .write64(register::CONTROL, active & !control::EVENTS);
        let is_stopped = || self.registers.read64(register::STATUS) & status::EVENTS_RUNNING == 0;
        if wait(is_stopped).is_err() {
            return;
        }
        self.head = 0;
        self.registers.write64(register::EVENTS_HEAD, 0);
        self.registers.write64(register::EVENTS_TAIL, 0);
        // Si cancella scrivendolo.
        self.registers.write64(register::STATUS, status::OVERFLOW);
        self.registers.write64(register::CONTROL, active);
    }
}

impl Unit for AmdVi {
    fn layout(&self) -> Layout {
        Layout {
            format: Format::Amd,
            levels: amd::LEVELS,
            has_large_pages: true,
            // Legge tabelle e comandi attraverso la cache.
            needs_flush: false,
            domains: amd::DOMAINS,
            messages: None,
        }
    }

    fn enable(&mut self) -> Result<(), Unresponsive> {
        // Il firmware può averla lasciata in funzione con le proprie tabelle.
        let from_firmware = self.registers.read64(register::CONTROL) & control::FROM_FIRMWARE;
        self.registers.write64(register::CONTROL, from_firmware);
        let running = status::EVENTS_RUNNING | status::COMMANDS_RUNNING;
        wait(|| self.registers.read64(register::STATUS) & running == 0)?;

        (self.tail, self.head) = (0, 0);
        for (register, value) in [
            (register::DEVICE_TABLE, amd::device_table(self.devices)),
            (register::COMMANDS, amd::queue(self.commands)),
            (register::EVENTS, amd::queue(self.events)),
            (register::EXCLUSION, 0),
            (register::COMMANDS_HEAD, 0),
            (register::COMMANDS_TAIL, 0),
            (register::EVENTS_HEAD, 0),
            (register::EVENTS_TAIL, 0),
        ] {
            self.registers.write64(register, value);
        }
        let queues = control::COHERENT | control::EVENTS | control::COMMANDS;
        self.registers
            .write64(register::CONTROL, from_firmware | queues | control::ENABLED);
        self.execute(&[invalidate::ALL])
    }

    fn attach(&mut self, source: u16, identifier: u16, domain: &Domain) -> Option<()> {
        self.set_memory(source, amd::memory(domain, identifier));
        Some(())
    }

    fn detach(&mut self, source: u16, identifier: u16) -> Result<(), Unresponsive> {
        self.set_memory(source, amd::NO_MEMORY);
        self.invalidate(source, identifier)
    }

    fn invalidate(&mut self, source: u16, identifier: u16) -> Result<(), Unresponsive> {
        self.execute(&[
            invalidate::device(source),
            invalidate::translations(identifier),
        ])
    }

    fn connect(
        &mut self,
        number: u16,
        source: u16,
        direct: InterruptMessage,
    ) -> Result<InterruptMessage, CallError> {
        let word = self.entry(source) + 16;
        let table = match amd::interrupt_table(self.tables.read(word)) {
            Some(table) => table,
            // Resta assegnata: i dispositivi con interrupt sono pochi.
            None => self.tables.allocate().ok_or(CallError::Memory)?,
        };
        let controller = (direct.address >> 12) as u8;
        let value = amd::interrupt_entry(direct.value as u8, controller);
        self.write_interrupt(table, number, value);
        self.tables.write(word, amd::interrupts(table));
        self.sources[usize::from(number)] = Some(source);
        self.execute(&[invalidate::device(source), invalidate::interrupts(source)])
            .map_err(|_| CallError::Closed)?;
        Ok(InterruptMessage {
            address: amd::INTERRUPT_ADDRESS,
            value: number.into(),
        })
    }

    fn disconnect(&mut self, number: u16) {
        let Some(source) = self.sources[usize::from(number)].take() else {
            return;
        };
        let word = self.tables.read(self.entry(source) + 16);
        if let Some(table) = amd::interrupt_table(word) {
            self.write_interrupt(table, number, 0);
            let _ = self.execute(&[invalidate::interrupts(source)]);
        }
    }

    fn take_faults(&mut self, report: &mut dyn FnMut(Fault)) {
        let tail = self.registers.read64(register::EVENTS_TAIL) & (PAGE_SIZE - 16);
        while self.head != tail {
            let entry = self.events + self.head;
            let event = [self.tables.read(entry), self.tables.read(entry + 8)];
            if let Some(fault) = amd::fault(event) {
                report(fault);
            }
            self.head = (self.head + 16) % PAGE_SIZE;
        }
        self.registers.write64(register::EVENTS_HEAD, self.head);
        if self.registers.read64(register::STATUS) & status::OVERFLOW != 0 {
            self.restart_events();
        }
    }
}
