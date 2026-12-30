//! Unità Arm SMMUv3.
//!
//! Un dispositivo senza dominio proprio ne usa uno comune, che comprende solo la pagina in cui si inviano gli interrupt.
//! Il controller degli interrupt accetta comunque soltanto quelli assegnati a chi scrive.

use core::sync::atomic::{Ordering, fence};

use nova_abi::CallError;
use nova_hal::{InterruptMessage, PAGE_SIZE};
use nova_iommu::smmu::{self, Features, command, control, register, when_off};
use nova_iommu::{Domain, Fault, Format, Tables};

use super::{Layout, Registers, Unit, Unresponsive, wait};
use crate::memory::TablePages;
use crate::messages::{self, DeviceNumbers};

/// Una parte della tabella dei dispositivi, seguita dalla descrizione del dominio di ciascuno.
const DEVICES_LENGTH: u64 = smmu::PART as u64 * smmu::DEVICE_ENTRY_SIZE;
const PART_LENGTH: u64 = DEVICES_LENGTH + smmu::PART as u64 * smmu::DOMAIN_ENTRY_SIZE;

pub(super) struct Smmu {
    registers: Registers,
    features: Features,
    numbers: DeviceNumbers,
    tables: TablePages,
    /// Tabella principale: indica le parti, create quando servono.
    devices: u64,
    /// Bit dei numeri compresi nella tabella.
    device_bits: u32,
    /// Descrizione del dominio comune.
    common: u64,
    commands: u64,
    /// Posizione del prossimo comando.
    tail: u32,
    events: u64,
    /// Posizione del prossimo evento da leggere.
    head: u32,
}

impl Smmu {
    /// `None` se l'unità manca di una funzione necessaria o se la memoria non basta.
    pub(super) fn new(physical: u64, numbers: DeviceNumbers) -> Option<Self> {
        let registers = Registers::map(physical, smmu::REGISTERS).ok()?;
        let [first, sizes, addresses] = [register::FEATURES, register::SIZES, register::ADDRESSES]
            .map(|register| registers.read32(register));
        let features = smmu::features(first, sizes, addresses)?;
        let last = (0..=u16::MAX)
            .filter_map(|source| numbers.of(source))
            .max()?;
        let device_bits = u32::BITS - last.leading_zeros();
        if device_bits > features.device_bits {
            return None;
        }
        // Ogni scrittura arriva in memoria prima della successiva: le voci cambiano mentre l'unità le usa.
        let mut tables = TablePages::new(None, true);
        let length = smmu::device_table_size(device_bits).next_multiple_of(PAGE_SIZE);
        let mut unit = Self {
            registers,
            features,
            numbers,
            devices: tables.allocate_large(length)?,
            device_bits,
            common: tables.allocate()?,
            commands: tables.allocate()?,
            tail: 0,
            events: tables.allocate()?,
            head: 0,
            tables,
        };
        // Resta per sempre, con le sue tabelle.
        let (domain, _) = unit.layout().domain(0, None).ok()?;
        unit.write_domain(unit.common, &domain, 0);
        Some(unit)
    }

    fn write_domain(&mut self, address: u64, domain: &Domain, identifier: u16) {
        let words = self.features.domain(domain, identifier);
        for (index, word) in words.into_iter().enumerate().rev() {
            self.tables.write(address + 8 * index as u64, word);
        }
    }

    /// Numero di un dispositivo e sua voce, in una parte della tabella creata al primo uso. `None` se la memoria è
    /// esaurita.
    fn entry(&mut self, source: u16) -> Option<(u32, u64)> {
        let device = self.numbers.of(source)?;
        let link = self.devices + u64::from(device / smmu::PART) * 8;
        let part = match smmu::part_address(self.tables.read(link)) {
            Some(part) => part,
            None => {
                let part = self.tables.allocate_large(PART_LENGTH)?;
                for index in 0..u64::from(smmu::PART) {
                    let entry = part + index * smmu::DEVICE_ENTRY_SIZE;
                    self.tables.write(entry + 8, smmu::DEVICE_OPTIONS);
                    self.tables.write(entry, smmu::device(self.common));
                }
                self.tables.write(link, smmu::part(part));
                part
            }
        };
        let index = u64::from(device % smmu::PART);
        Some((device, part + index * smmu::DEVICE_ENTRY_SIZE))
    }

    /// Esegue i comandi e attende la loro fine.
    fn execute(&mut self, commands: &[[u64; 2]]) -> Result<(), Unresponsive> {
        let bits = self.features.command_bits;
        for [low, high] in commands.iter().chain([&command::WAIT]) {
            let index = u64::from(self.tail & ((1 << bits) - 1));
            let place = self.commands + index * smmu::COMMAND_SIZE;
            self.tables.write(place, *low);
            self.tables.write(place + 8, *high);
            self.tail = smmu::advance(self.tail, bits);
        }
        // Le scritture precedenti, anche nelle tabelle dei domini, sono già concluse: vedere `TablePages::new`.
        self.registers
            .write32(register::COMMANDS_WRITTEN, self.tail);
        wait(|| self.registers.read32(register::COMMANDS_READ) == self.tail)
    }

    fn set_control(&mut self, value: u32) -> Result<(), Unresponsive> {
        self.registers.write32(register::CONTROL, value);
        wait(|| self.registers.read32(register::CONTROL_DONE) == value)
    }
}

impl Unit for Smmu {
    fn layout(&self) -> Layout {
        Layout {
            format: Format::Arm,
            levels: smmu::LEVELS,
            has_large_pages: true,
            // Legge le tabelle attraverso la cache.
            needs_flush: false,
            domains: self.features.domains,
            messages: messages::page(),
        }
    }

    fn enable(&mut self) -> Result<(), Unresponsive> {
        // Il firmware può averla lasciata in funzione con le proprie tabelle. Mentre è spenta rifiuta tutto.
        let refuse = when_off::REFUSE | when_off::UPDATE;
        let is_ready =
            |registers: &Registers| registers.read32(register::WHEN_OFF) & when_off::UPDATE == 0;
        wait(|| is_ready(&self.registers))?;
        self.registers.write32(register::WHEN_OFF, refuse);
        wait(|| is_ready(&self.registers))?;
        self.set_control(0)?;

        (self.tail, self.head) = (0, 0);
        self.registers.write32(register::INTERRUPTS, 0);
        self.registers.write32(register::CACHE, smmu::CACHE);
        self.registers.write32(register::OPTIONS, smmu::OPTIONS);
        let format = smmu::device_table_format(self.device_bits);
        self.registers
            .write32(register::DEVICE_TABLE_FORMAT, format);
        for (register, value) in [
            (register::DEVICE_TABLE, smmu::device_table(self.devices)),
            (
                register::COMMANDS,
                smmu::queue(self.commands, self.features.command_bits),
            ),
            (
                register::EVENTS,
                smmu::queue(self.events, self.features.event_bits),
            ),
        ] {
            self.registers.write64(register, value);
        }
        for register in [
            register::COMMANDS_WRITTEN,
            register::COMMANDS_READ,
            register::EVENTS_WRITTEN,
            register::EVENTS_READ,
        ] {
            self.registers.write32(register, 0);
        }
        self.set_control(control::COMMANDS)?;
        self.execute(&[command::FORGET_DEVICES, command::FORGET_TRANSLATIONS])?;
        let queues = control::COMMANDS | control::EVENTS | control::CHECK_TRANSLATED;
        self.set_control(queues)?;
        self.set_control(queues | control::ENABLED)
    }

    fn attach(&mut self, source: u16, identifier: u16, domain: &Domain) -> Option<()> {
        let (_, entry) = self.entry(source)?;
        // La descrizione sta alla stessa posizione, nella seconda metà della parte. Nessuno la usa dall'ultimo
        // `detach`.
        let description = entry + DEVICES_LENGTH;
        self.write_domain(description, domain, identifier);
        self.tables.write(entry, smmu::device(description));
        Some(())
    }

    fn detach(&mut self, source: u16, identifier: u16) -> Result<(), Unresponsive> {
        let (_, entry) = self.entry(source).ok_or(Unresponsive)?;
        self.tables.write(entry, smmu::device(self.common));
        self.invalidate(source, identifier)
    }

    fn invalidate(&mut self, source: u16, identifier: u16) -> Result<(), Unresponsive> {
        let (device, _) = self.entry(source).ok_or(Unresponsive)?;
        self.execute(&[
            command::forget_device(device),
            command::forget_domain(identifier),
        ])
    }

    fn connect(
        &mut self,
        _: u16,
        source: u16,
        direct: InterruptMessage,
    ) -> Result<InterruptMessage, CallError> {
        // Prima di allora ogni suo accesso è rifiutato, anche l'interrupt.
        let (device, _) = self.entry(source).ok_or(CallError::Memory)?;
        self.execute(&[command::forget_device(device)])
            .map_err(|_| CallError::Closed)?;
        Ok(direct)
    }

    /// Lo rifiuta il controller: vedere [`messages::disconnect`].
    fn disconnect(&mut self, _: u16) {}

    fn take_faults(&mut self, report: &mut dyn FnMut(Fault)) {
        let bits = self.features.event_bits;
        let written = self.registers.read32(register::EVENTS_WRITTEN);
        // Gli eventi si leggono dopo la loro posizione.
        fence(Ordering::Acquire);
        for _ in 0..1 << bits {
            if self.head == written & !smmu::OVERFLOW {
                break;
            }
            let index = u64::from(self.head & ((1 << bits) - 1));
            let place = self.events + index * smmu::EVENT_SIZE;
            let event = [0, 8, 16].map(|offset| self.tables.read(place + offset));
            if let Some(fault) = smmu::fault(event, |device| self.numbers.source_of(device)) {
                report(fault);
            }
            self.head = smmu::advance(self.head, bits);
        }
        // Conferma anche gli eventi andati persi, senza cui l'unità non segnalerebbe i prossimi.
        self.registers
            .write32(register::EVENTS_READ, self.head | written & smmu::OVERFLOW);
    }
}
