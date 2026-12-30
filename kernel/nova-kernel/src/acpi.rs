//! Ricerca delle tabelle ACPI che servono al kernel.

use nova_acpi::{
    DeviceIsolation, FirmwareCalls, HEADER_SIZE, MessageRoutes, Nodes, PciConfiguration, PowerOff,
    PowerRegisters, PowerTimer, Processors, ResetRegister, Sleep, Table, table_length,
};
use nova_boot_protocol::{BootInfo, PhysRange, Rsdp};

use crate::boot_data;

/// Dati ricavati dal firmware. Un dato assente o non valido vale `None`.
#[derive(Default)]
pub(crate) struct AcpiTables<'a> {
    pub(crate) power_timer: Option<PowerTimer>,
    pub(crate) reset: Option<ResetRegister>,
    pub(crate) firmware_calls: Option<FirmwareCalls>,
    pub(crate) power_off: Option<PowerOff>,
    pub(crate) sleep: Option<Sleep>,
    pub(crate) processors: Option<Processors<'a>>,
    pub(crate) nodes: Option<Nodes<'a>>,
    pub(crate) pci: Option<PciConfiguration>,
    pub(crate) isolation: Option<DeviceIsolation<'a>>,
    pub(crate) message_routes: Option<MessageRoutes<'a>>,
}

/// Legge le tabelle. Ignora quelle non valide, segnalandole.
pub(crate) fn read_tables<'a>(info: &BootInfo<'a>) -> AcpiTables<'a> {
    let mut tables = AcpiTables::default();
    // `print_summary` ha già segnalato i problemi della RSDP.
    let Ok(Some(range)) = info.rsdp() else {
        return tables;
    };
    let Ok(rsdp) = Rsdp::parse(boot_data::read(info, range)) else {
        return tables;
    };
    let Some(root) = read_table(info, rsdp.table) else {
        println!("ACPI: elenco delle tabelle non valido");
        return tables;
    };
    let addresses = match root.addresses() {
        Ok(addresses) => addresses,
        Err(error) => {
            println!("ACPI: elenco delle tabelle non valido ({error:?})");
            return tables;
        }
    };
    for address in addresses {
        let Some(table) = read_table(info, address) else {
            println!("ACPI: tabella all'indirizzo {address:#x} ignorata");
            continue;
        };
        let result = match &table.signature() {
            b"FACP" => PowerRegisters::parse(&table)
                .map(|registers| {
                    // I valori da scrivere nei registri stanno in un'altra tabella.
                    let found = registers.and_then(|registers| {
                        Some((registers, read_table(info, registers.definitions)?))
                    });
                    if let Some((registers, definitions)) = found {
                        tables.power_off = registers.power_off(&definitions);
                        tables.sleep = registers.sleep(&definitions);
                    }
                })
                .and_then(|()| ResetRegister::parse(&table))
                .map(|register| tables.reset = register)
                .and_then(|()| FirmwareCalls::parse(&table))
                .map(|calls| tables.firmware_calls = calls)
                .and_then(|()| PowerTimer::parse(&table))
                .map(|timer| tables.power_timer = timer),
            b"APIC" => Processors::parse(&table).map(|list| tables.processors = Some(list)),
            b"SRAT" => Nodes::parse(&table).map(|nodes| tables.nodes = Some(nodes)),
            b"MCFG" => PciConfiguration::parse(&table).map(|area| tables.pci = area),
            b"DMAR" | b"IVRS" => {
                DeviceIsolation::parse(&table).map(|unit| tables.isolation = Some(unit))
            }
            b"IORT" => {
                MessageRoutes::parse(&table).map(|routes| tables.message_routes = Some(routes))
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            println!("ACPI: tabella non valida, ignorata ({error:?})");
        }
    }
    tables
}

fn read_table<'a>(info: &BootInfo<'a>, address: u64) -> Option<Table<'a>> {
    let read = |length: usize| {
        let range = PhysRange::new(address, length as u64)?;
        boot_data::try_read(info, range)
    };
    let length = table_length(read(HEADER_SIZE)?).ok()?;
    Table::parse(read(length)?).ok()
}
