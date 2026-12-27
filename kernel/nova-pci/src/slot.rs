//! Alloggiamenti PCI Express in cui si collegano e si tolgono dispositivi a computer acceso.

use crate::{Address, Configuration, EXPRESS, Function, Kind, find_capability, halves, register};

/// Alloggiamento oltre un collegamento, che ne segnala le novità.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    /// Collegamento che lo controlla.
    pub bridge: Address,
    /// Bus del dispositivo che vi si trova.
    pub bus: u8,
    /// Interrupt del collegamento con cui avvisa.
    pub interrupt: u16,
    express: u16,
    has_power: bool,
    /// Conferma ogni comando.
    confirms: bool,
    /// Dice quando il dispositivo è raggiungibile.
    reports_link: bool,
}

/// Alimentazione dell'alloggiamento e sua spia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    On,
    /// Acceso, con la spia che lampeggia: il dispositivo sta per spegnersi, e non va ancora tolto.
    Leaving,
    Off,
}

/// Novità di un alloggiamento, dall'ultima lettura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// L'utente ha premuto il pulsante accanto all'alloggiamento.
    pub is_button_pressed: bool,
    /// Un dispositivo è stato inserito o tolto.
    pub has_changed: bool,
    pub is_present: bool,
}

impl Slot {
    const DEVICE_CONTROL: u16 = 0x08;
    const LINK_CONTROL: u16 = 0x10;
    const CONTROL: u16 = 0x18;

    const BUTTON: u16 = 1 << 0;
    const PRESENCE: u16 = 1 << 3;
    const COMPLETED: u16 = 1 << 4;
    const INTERRUPT: u16 = 1 << 5;
    const LAMP: u16 = 0b11 << 8;
    const POWER_OFF: u16 = 1 << 10;

    /// `None` se oltre la funzione non c'è un alloggiamento di questo tipo.
    pub fn read(configuration: &mut impl Configuration, function: &Function) -> Option<Self> {
        const ROOT_PORT: u16 = 4;
        const SWITCH_PORT: u16 = 6;
        const HAS_SLOT: u16 = 1 << 8;
        const REPORTS_LINK: u32 = 1 << 20;
        const HAS_POWER: u32 = 1 << 1;
        const SUPPORTED: u32 = 1 << 6;
        const NO_CONFIRMATION: u32 = 1 << 18;
        let Kind::Bridge(bus) = function.kind else {
            return None;
        };
        let bridge = function.address;
        let express = find_capability(configuration, bridge, EXPRESS)?;
        let [flags, _] = halves(configuration.read(bridge, express));
        let port = flags >> 4 & 0xf;
        let abilities = configuration.read(bridge, express + 0x14);
        if !matches!(port, ROOT_PORT | SWITCH_PORT)
            || flags & HAS_SLOT == 0
            || abilities & SUPPORTED == 0
        {
            return None;
        }
        Some(Self {
            bridge,
            bus,
            interrupt: flags >> 9 & 0x1f,
            express,
            has_power: abilities & HAS_POWER != 0,
            confirms: abilities & NO_CONFIRMATION == 0,
            reports_link: configuration.read(bridge, express + 0x0c) & REPORTS_LINK != 0,
        })
    }

    /// Cambia il registro di controllo. Prima di un altro comando va atteso [`Self::is_ready`].
    fn change(&self, configuration: &mut impl Configuration, clear: u16, set: u16) {
        let [_, control] = halves(configuration.read(self.bridge, self.express + Self::CONTROL));
        // La parte alta contiene le novità, che si azzerano scrivendo uno: restano intatte.
        let value = control & !clear | set;
        configuration.write(self.bridge, self.express + Self::CONTROL, value.into());
    }

    /// Inizia ad avvisare con [`Self::interrupt`].
    pub fn listen(&self, configuration: &mut impl Configuration) {
        let events = Self::BUTTON | Self::PRESENCE | Self::INTERRUPT;
        self.change(configuration, 0, events);
    }

    pub fn set_power(&self, configuration: &mut impl Configuration, power: Power) {
        let (lamp, off) = match power {
            Power::On => (0b01, 0),
            Power::Leaving => (0b10, 0),
            Power::Off => (0b11, Self::POWER_OFF),
        };
        // Senza interruttore il bit non va usato.
        let off = if self.has_power { off } else { 0 };
        self.change(configuration, Self::LAMP | Self::POWER_OFF, lamp << 8 | off);
    }

    /// Vero quando l'alloggiamento ha eseguito l'ultimo comando.
    pub fn is_ready(&self, configuration: &mut impl Configuration) -> bool {
        if !self.confirms {
            return true;
        }
        let register = self.express + Self::CONTROL;
        let [status, control] = halves(configuration.read(self.bridge, register));
        let is_completed = status & Self::COMPLETED != 0;
        if is_completed {
            let value = u32::from(Self::COMPLETED) << 16 | u32::from(control);
            configuration.write(self.bridge, register, value);
        }
        is_completed
    }

    /// Legge le novità e le azzera. Va chiamata dopo ogni avviso, prima di agire: ciò che accade dopo produce un altro
    /// avviso.
    pub fn take_status(&self, configuration: &mut impl Configuration) -> Status {
        const IS_PRESENT: u16 = 1 << 6;
        let register = self.express + Self::CONTROL;
        let value = configuration.read(self.bridge, register);
        if value == u32::MAX {
            // Il collegamento stesso non c'è più.
            return Status {
                is_button_pressed: false,
                has_changed: true,
                is_present: false,
            };
        }
        let [mut status, control] = halves(value);
        let news = status & (Self::BUTTON | Self::PRESENCE);
        if news != 0 {
            let value = u32::from(news) << 16 | u32::from(control);
            configuration.write(self.bridge, register, value);
            // Un dispositivo arrivato dopo la lettura non produce un altro avviso, se il suo bit era già acceso.
            [status, _] = halves(configuration.read(self.bridge, register));
        }
        Status {
            is_button_pressed: news & Self::BUTTON != 0,
            has_changed: news & Self::PRESENCE != 0,
            is_present: status & IS_PRESENT != 0,
        }
    }

    /// Vero se il dispositivo è raggiungibile, o se il collegamento non sa dirlo.
    pub fn is_linked(&self, configuration: &mut impl Configuration) -> bool {
        const ACTIVE: u16 = 1 << 13;
        let register = self.express + Self::LINK_CONTROL;
        let [status, _] = halves(configuration.read(self.bridge, register));
        !self.reports_link || status & ACTIVE != 0
    }

    /// Funzioni presenti nell'alloggiamento: contiene un solo dispositivo.
    pub fn functions(&self, configuration: &mut impl Configuration) -> [Option<Address>; 8] {
        const MULTIPLE: u32 = 1 << 23;
        let mut found = [None; 8];
        for (slot, function) in found.iter_mut().zip(0..) {
            let address = Address {
                bus: self.bus,
                device: 0,
                function,
            };
            let vendor = configuration.read(address, register::IDENTITY) as u16;
            // Uno è il valore di chi non è ancora pronto.
            *slot = (!matches!(vendor, 0xffff | 0x0001)).then_some(address);
            let header = configuration.read(address, register::HEADER);
            if function == 0 && (slot.is_none() || header & MULTIPLE == 0) {
                break;
            }
        }
        found
    }

    /// Dà alla funzione la stessa lunghezza dei messaggi del collegamento, che il firmware ha scelto senza conoscerla.
    /// Falso se non la sa usare.
    pub fn match_messages(&self, configuration: &mut impl Configuration, address: Address) -> bool {
        const LENGTH: u32 = 0b111 << 5;
        let Some(express) = find_capability(configuration, address, EXPRESS) else {
            return false;
        };
        let used = configuration.read(self.bridge, self.express + Self::DEVICE_CONTROL) & LENGTH;
        let longest = configuration.read(address, express + 4) & 0b111;
        if used >> 5 > longest {
            return false;
        }
        let register = express + Self::DEVICE_CONTROL;
        let control = configuration.read(address, register) & 0xffff & !LENGTH;
        configuration.write(address, register, control | used);
        true
    }
}
