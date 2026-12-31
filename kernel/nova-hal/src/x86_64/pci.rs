//! Configurazione PCI attraverso le porte, l'unico modo nei computer senza PCI Express.

use super::port;

const ADDRESS: u16 = 0xcf8;
const DATA: u16 = 0xcfc;
const ENABLED: u32 = 1 << 31;

/// Porte di un dispositivo PCI.
#[derive(Clone, Copy, Debug)]
pub struct DevicePorts(());

impl DevicePorts {
    /// # Safety
    ///
    /// Chi usa il valore indica solo porte di dispositivi PCI, che il kernel ha concesso a un programma.
    #[must_use]
    pub unsafe fn new() -> Option<Self> {
        Some(Self(()))
    }

    /// Legge `width` byte: 1, 2 o 4.
    #[must_use]
    pub fn read(self, port: u16, width: u16) -> u32 {
        // SAFETY: la porta è di un dispositivo del programma, come garantito in `new`. Il dispositivo raggiunge la
        // memoria solo se il kernel lo consente, qualunque registro si usi.
        unsafe {
            match width {
                1 => port::read(port).into(),
                2 => port::read_u16(port).into(),
                _ => port::read_u32(port),
            }
        }
    }

    /// Scrive i primi `width` byte: 1, 2 o 4.
    pub fn write(self, port: u16, width: u16, value: u32) {
        // SAFETY: come in `read`.
        unsafe {
            match width {
                1 => port::write(port, value as u8),
                2 => port::write_u16(port, value as u16),
                _ => port::write_u32(port, value),
            }
        }
    }
}

/// Le due porte. Ogni accesso ne usa due di seguito, quindi serve l'uso esclusivo.
#[derive(Debug)]
pub struct PciPorts(());

impl PciPorts {
    /// `None` se il computer non risponde a queste porte.
    ///
    /// # Safety
    ///
    /// Può esistere un solo valore di questo tipo alla volta.
    #[must_use]
    pub unsafe fn detect() -> Option<Self> {
        // SAFETY: la prima porta indica solo quale registro usare, e rileggerla non ha effetti.
        let found = unsafe {
            port::write_u32(ADDRESS, ENABLED);
            port::read_u32(ADDRESS)
        };
        (found == ENABLED).then_some(Self(()))
    }

    /// Registro da 32 bit. Dove non c'è nulla, o oltre i primi 256 byte, ogni bit vale uno.
    #[must_use]
    pub fn read(&mut self, bus: u8, device: u8, function: u8, offset: u16) -> u32 {
        let Some(address) = address(bus, device, function, offset) else {
            return u32::MAX;
        };
        // SAFETY: leggere un registro di configurazione non avvia trasferimenti.
        unsafe {
            port::write_u32(ADDRESS, address);
            port::read_u32(DATA)
        }
    }

    /// Oltre i primi 256 byte non ha effetto.
    ///
    /// # Safety
    ///
    /// La scrittura può attivare l'accesso di un dispositivo alla memoria o spostarne i registri: chi chiama ne
    /// garantisce gli effetti.
    pub unsafe fn write(&mut self, bus: u8, device: u8, function: u8, offset: u16, value: u32) {
        if let Some(address) = address(bus, device, function, offset) {
            // SAFETY: garantito da chi chiama.
            unsafe {
                port::write_u32(ADDRESS, address);
                port::write_u32(DATA, value);
            }
        }
    }
}

fn address(bus: u8, device: u8, function: u8, offset: u16) -> Option<u32> {
    let offset = u8::try_from(offset).ok()? & 0xfc;
    let device = u32::from(device & 31) << 11 | u32::from(function & 7) << 8;
    Some(ENABLED | u32::from(bus) << 16 | device | u32::from(offset))
}
