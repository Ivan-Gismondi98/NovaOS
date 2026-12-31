//! Registri che si raggiungono con le porte del processore, nei dispositivi più vecchi.

use crate::{Address, Configuration};

/// Porte di un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortRange {
    pub start: u16,
    /// Potenza di due, al massimo 256.
    pub length: u16,
}

impl PortRange {
    /// Sotto si trovano i componenti della scheda madre, che nessun dispositivo PCI può occupare.
    const FIRST: u16 = 0x400;
    /// Con queste si cambia la configurazione di ogni dispositivo.
    const CONFIGURATION: Self = Self {
        start: 0xcf8,
        length: 8,
    };

    /// Interpreta il registro di una regione, prima e dopo avervi scritto tutti uno. `None` se il firmware non ha
    /// dato un indirizzo, o se non è utilizzabile.
    pub(crate) fn measured(value: u32, size: u32) -> Option<Self> {
        const FLAGS: u32 = 3;
        // La parte alta può mancare: le porte sono comunque 65536.
        let start = u16::try_from(value & !FLAGS).ok()?;
        let length = (!(size & !FLAGS) as u16).wrapping_add(1);
        let is_valid = start >= Self::FIRST
            && length.is_power_of_two()
            && (4..=256).contains(&length)
            && start.is_multiple_of(length);
        let range = Self { start, length };
        (is_valid && !range.overlaps(&Self::CONFIGURATION)).then_some(range)
    }

    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let end = |range: &Self| u32::from(range.start) + u32::from(range.length);
        u32::from(self.start) < end(other) && u32::from(other.start) < end(self)
    }

    /// Porta a questa distanza dalla prima, se un accesso di `width` byte resta nell'intervallo ed è allineato.
    #[must_use]
    pub fn port(&self, offset: u16, width: u16) -> Option<u16> {
        let is_inside = offset
            .checked_add(width)
            .is_some_and(|end| end <= self.length);
        (matches!(width, 1 | 2 | 4) && is_inside && offset.is_multiple_of(width))
            .then(|| self.start + offset)
    }
}

/// Impedisce al firmware di usare un controller USB 1.1 di tipo UHCI, per esempio per far sembrare PS/2 una tastiera. Il
/// registro (`LEGSUP`) si trova nella configurazione, che i driver non possono scrivere.
pub fn exclude_old_usb_firmware(configuration: &mut impl Configuration, address: Address) {
    const REGISTER: u16 = 0xc0;
    /// Avvisi già inviati, che si azzerano scrivendoli. Il resto, a zero, spegne quelli futuri.
    const SENT: u32 = 0x8f00;
    let others = configuration.read(address, REGISTER) & 0xffff_0000;
    configuration.write(address, REGISTER, others | SENT);
}
