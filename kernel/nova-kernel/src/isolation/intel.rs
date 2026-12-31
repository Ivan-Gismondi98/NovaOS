//! Unità Intel VT-d.

use nova_abi::CallError;
use nova_hal::{InterruptMessage, PAGE_SIZE};
use nova_iommu::intel::{self, FAULT_RECORDED, Features, command, invalidate, register};
use nova_iommu::{Domain, Fault, Format, Tables};

use super::{INTERRUPTS, Layout, Registers, Unit, Unresponsive, wait};
use crate::memory::TablePages;

pub(super) struct Vtd {
    registers: Registers,
    features: Features,
    tables: TablePages,
    /// Tabella principale, con una voce per bus.
    root: u64,
    /// Una pagina di descrizioni, una per ognuno degli [`INTERRUPTS`].
    interrupts: u64,
    queue: u64,
    /// Prossimo posto libero nella coda.
    tail: u64,
    /// Parola in cui l'unità conferma i comandi eseguiti.
    status: u64,
    /// Ultimo valore atteso in `status`.
    sequence: u32,
}

impl Vtd {
    /// `None` se l'unità manca di una funzione necessaria o se la memoria non basta.
    pub(super) fn new(physical: u64) -> Option<Self> {
        let registers = Registers::map(physical, PAGE_SIZE).ok()?;
        let features = Features::new(
            registers.read64(register::CAPABILITY),
            registers.read64(register::EXTENDED_CAPABILITY),
        )
        .filter(|features| features.faults + features.fault_count * 16 <= PAGE_SIZE)?;
        let mut tables = TablePages::new(None, features.needs_flush);
        Some(Self {
            registers,
            features,
            root: tables.allocate()?,
            interrupts: tables.allocate()?,
            queue: tables.allocate()?,
            status: tables.allocate()?,
            tail: 0,
            sequence: 0,
            tables,
        })
    }

    /// Esegue un comando e attende che abbia effetto.
    fn set(&mut self, bit: u32, enabled: bool) -> Result<(), Unresponsive> {
        let current = self.registers.read32(register::STATUS) & command::PERSISTENT;
        let value = if enabled {
            current | bit
        } else {
            current & !bit
        };
        self.registers.write32(register::COMMAND, value);
        wait(|| (self.registers.read32(register::STATUS) & bit != 0) == enabled)
    }

    /// Fa scartare all'unità ogni copia delle tabelle. Al ritorno sono conclusi anche gli accessi
    /// che le usavano.
    fn invalidate_all(&mut self) -> Result<(), Unresponsive> {
        self.sequence = self.sequence.wrapping_add(1);
        let commands = [
            invalidate::CONTEXTS,
            invalidate::TRANSLATIONS,
            invalidate::INTERRUPTS,
            invalidate::then_write(self.sequence, self.status),
        ];
        for [low, high] in commands {
            self.tables.write(self.queue + self.tail, low);
            self.tables.write(self.queue + self.tail + 8, high);
            self.tail = (self.tail + 16) % PAGE_SIZE;
        }
        self.registers.write64(register::QUEUE_TAIL, self.tail);
        wait(|| self.tables.read(self.status) as u32 == self.sequence)
    }

    /// Scrive una voce in modo che l'unità non ne veda mai una valida e incompleta.
    fn write_entry(&mut self, address: u64, [low, high]: [u64; 2]) {
        self.tables.write(address, 0);
        self.tables.write(address + 8, high);
        self.tables.write(address, low);
    }

    /// Indirizzo della voce di un dispositivo.
    fn context(&mut self, source: u16) -> Option<u64> {
        let root = self.root + u64::from(source >> 8) * 16;
        let mut entry = self.tables.read(root);
        if entry == 0 {
            // Resta assegnata: i bus sono pochi.
            let table = self.tables.allocate()?;
            self.write_entry(root, intel::root_entry(table));
            entry = table;
        }
        Some((entry & !(PAGE_SIZE - 1)) + u64::from(source & 0xff) * 16)
    }
}

impl Unit for Vtd {
    fn layout(&self) -> Layout {
        let features = &self.features;
        Layout {
            format: Format::Intel,
            levels: features.levels,
            has_large_pages: features.has_large_pages,
            needs_flush: features.needs_flush,
            domains: features.domains,
            messages: None,
        }
    }

    fn enable(&mut self) -> Result<(), Unresponsive> {
        /// Dimensione della tabella: 2 elevato a questo valore più uno.
        const INTERRUPT_SIZE: u64 = INTERRUPTS.ilog2() as u64 - 1;
        // Il firmware può averla lasciata in funzione con le proprie tabelle.
        for active in [command::TRANSLATION, command::INTERRUPTS, command::QUEUE] {
            self.set(active, false)?;
        }
        self.tail = 0;
        self.registers.write64(register::QUEUE_TAIL, 0);
        self.registers.write64(register::QUEUE_ADDRESS, self.queue);
        self.set(command::QUEUE, true)?;

        self.registers.write64(register::ROOT_TABLE, self.root);
        self.set(command::SET_ROOT_TABLE, true)?;
        self.registers
            .write64(register::INTERRUPT_TABLE, self.interrupts | INTERRUPT_SIZE);
        self.set(command::SET_INTERRUPT_TABLE, true)?;
        self.invalidate_all()?;

        self.set(command::TRANSLATION, true)?;
        self.set(command::INTERRUPTS, true)
    }

    fn attach(&mut self, source: u16, identifier: u16, domain: &Domain) -> Option<()> {
        let context = self.context(source)?;
        self.write_entry(context, intel::context_entry(domain, identifier));
        Some(())
    }

    fn detach(&mut self, source: u16, _identifier: u16) -> Result<(), Unresponsive> {
        // La tabella esiste già: l'ha creata `attach`.
        let context = self.context(source).ok_or(Unresponsive)?;
        self.write_entry(context, [0, 0]);
        self.invalidate_all()
    }

    fn invalidate(&mut self, _source: u16, _identifier: u16) -> Result<(), Unresponsive> {
        self.invalidate_all()
    }

    fn connect(
        &mut self,
        number: u16,
        source: u16,
        direct: InterruptMessage,
    ) -> Result<InterruptMessage, CallError> {
        let controller = (direct.address >> 12) as u8;
        let values = intel::interrupt_entry(direct.value as u8, controller, source);
        self.write_entry(self.interrupts + u64::from(number) * 16, values);
        self.invalidate_all().map_err(|_| CallError::Closed)?;
        Ok(InterruptMessage {
            address: intel::interrupt_address(number),
            value: 0,
        })
    }

    fn disconnect(&mut self, number: u16) {
        self.write_entry(self.interrupts + u64::from(number) * 16, [0, 0]);
        let _ = self.invalidate_all();
    }

    fn take_faults(&mut self, report: &mut dyn FnMut(Fault)) {
        for index in 0..self.features.fault_count {
            let offset = self.features.faults + index * 16;
            let low = self.registers.read64(offset);
            let high = self.registers.read64(offset + 8);
            if let Some(fault) = intel::fault([low, high]) {
                self.registers.write64(offset + 8, FAULT_RECORDED);
                report(fault);
            }
        }
        // Ogni bit si cancella scrivendolo.
        let status = self.registers.read32(register::FAULT_STATUS);
        self.registers.write32(register::FAULT_STATUS, status);
    }
}
