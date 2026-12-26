use core::hint;
use core::sync::atomic::{Ordering, fence};

use crate::{Error, Layout, Location, Queue, Registers};

/// Registri comuni, come scostamento in byte.
mod register {
    pub(super) const DEVICE_FEATURES_PART: usize = 0;
    pub(super) const DEVICE_FEATURES: usize = 4;
    pub(super) const DRIVER_FEATURES_PART: usize = 8;
    pub(super) const DRIVER_FEATURES: usize = 12;
    pub(super) const CONFIGURATION_INTERRUPT: usize = 16;
    pub(super) const STATUS: usize = 20;
    pub(super) const QUEUE: usize = 22;
    pub(super) const QUEUE_SIZE: usize = 24;
    pub(super) const QUEUE_INTERRUPT: usize = 26;
    pub(super) const QUEUE_ENABLED: usize = 28;
    pub(super) const QUEUE_NOTIFY: usize = 30;
    pub(super) const QUEUE_ADDRESSES: [usize; 3] = [32, 40, 48];
    pub(super) const LENGTH: usize = 56;
}

mod status {
    pub(super) const RECOGNIZED: u8 = 1;
    pub(super) const DRIVER: u8 = 2;
    pub(super) const READY: u8 = 4;
    pub(super) const FEATURES_ACCEPTED: u8 = 8;
    pub(super) const NEEDS_RESET: u8 = 64;
}

/// Interfaccia VirtIO 1.x, sempre necessaria.
const VERSION_1: u64 = 1 << 32;
/// Il dispositivo usa gli indirizzi assegnati dal sistema e non quelli fisici diretti.
const PLATFORM_ADDRESSES: u64 = 1 << 33;
const NO_INTERRUPT: u16 = 0xffff;

/// Registri di un dispositivo VirtIO.
#[derive(Clone, Copy, Debug)]
pub struct Transport {
    common: Registers,
    notify: Registers,
    notify_step: u32,
    device: Option<Registers>,
}

impl Transport {
    /// Trova i gruppi di registri nelle regioni già accessibili. `region` ne restituisce una dal
    /// numero.
    pub fn new(
        layout: &Layout,
        mut region: impl FnMut(u8) -> Option<Registers>,
    ) -> Result<Self, Error> {
        let mut part = |location: Location| {
            region(location.region)?.part(location.offset as usize, location.length as usize)
        };
        let common = part(layout.common)
            .filter(|common| common.length() >= register::LENGTH)
            .ok_or(Error::Layout)?;
        Ok(Self {
            common,
            notify: part(layout.notify).ok_or(Error::Layout)?,
            notify_step: layout.notify_step,
            device: layout.device.and_then(part),
        })
    }

    /// Registri propri del tipo di dispositivo.
    #[must_use]
    pub fn device_registers(&self) -> Option<Registers> {
        self.device
    }

    /// Indica se il dispositivo è nello stato iniziale, senza code attive.
    #[must_use]
    pub fn is_initial(&self) -> bool {
        self.common.read::<u8>(register::STATUS) == 0
    }

    /// Ripristina il dispositivo e concorda le funzioni. Restituisce quelle accettate tra `wanted`.
    pub fn start(&self, wanted: u64) -> Result<u64, Error> {
        const ATTEMPTS: usize = 1_000_000;
        self.common.write(register::STATUS, 0_u8);
        let mut attempts = 0..ATTEMPTS;
        while self.common.read::<u8>(register::STATUS) != 0 {
            attempts.next().ok_or(Error::Reset)?;
            hint::spin_loop();
        }
        self.add_status(status::RECOGNIZED);
        self.add_status(status::DRIVER);

        let offered = [0, 1_u32].map(|part| {
            self.common.write(register::DEVICE_FEATURES_PART, part);
            u64::from(self.common.read::<u32>(register::DEVICE_FEATURES)) << (32 * part)
        });
        let offered = offered[0] | offered[1];
        if offered & VERSION_1 == 0 {
            return Err(Error::Features);
        }
        let accepted = offered & (wanted | VERSION_1 | PLATFORM_ADDRESSES);
        for part in [0, 1_u32] {
            self.common.write(register::DRIVER_FEATURES_PART, part);
            let value = (accepted >> (32 * part)) as u32;
            self.common.write(register::DRIVER_FEATURES, value);
        }
        self.add_status(status::FEATURES_ACCEPTED);
        if self.common.read::<u8>(register::STATUS) & status::FEATURES_ACCEPTED == 0 {
            return Err(Error::Features);
        }
        self.common
            .write(register::CONFIGURATION_INTERRUPT, NO_INTERRUPT);
        Ok(accepted & wanted)
    }

    fn add_status(&self, value: u8) {
        let current: u8 = self.common.read(register::STATUS);
        self.common.write(register::STATUS, current | value);
    }

    /// Attiva una coda, dopo [`Self::start`], e la collega a un interrupt del dispositivo.
    pub fn add_queue(&self, index: u16, queue: &Queue, interrupt: u16) -> Result<Notifier, Error> {
        self.common.write(register::QUEUE, index);
        let maximum: u16 = self.common.read(register::QUEUE_SIZE);
        if maximum < queue.size() {
            return Err(Error::Queue);
        }
        self.common.write(register::QUEUE_SIZE, queue.size());
        self.common.write(register::QUEUE_INTERRUPT, interrupt);
        if self.common.read::<u16>(register::QUEUE_INTERRUPT) != interrupt {
            return Err(Error::Queue);
        }
        for (register, address) in register::QUEUE_ADDRESSES.into_iter().zip(queue.addresses()) {
            self.common.write_u64(register, address);
        }
        let position = usize::from(self.common.read::<u16>(register::QUEUE_NOTIFY));
        let offset = position
            .checked_mul(self.notify_step as usize)
            .filter(|offset| offset.is_multiple_of(2))
            .filter(|offset| *offset <= self.notify.length().saturating_sub(2))
            .ok_or(Error::Layout)?;
        self.common.write(register::QUEUE_ENABLED, 1_u16);
        Ok(Notifier {
            registers: self.notify,
            offset,
            index,
        })
    }

    /// Collega a un interrupt le modifiche ai registri propri del dispositivo, dopo [`Self::start`].
    pub fn connect_changes(&self, interrupt: u16) -> Result<(), Error> {
        self.common
            .write(register::CONFIGURATION_INTERRUPT, interrupt);
        if self.common.read::<u16>(register::CONFIGURATION_INTERRUPT) == interrupt {
            Ok(())
        } else {
            Err(Error::Queue)
        }
    }

    /// Dopo aver attivato le code, avvia il dispositivo.
    pub fn finish(&self) {
        self.add_status(status::READY);
    }

    /// Indica se il dispositivo segnala un proprio errore e va ripristinato.
    #[must_use]
    pub fn needs_reset(&self) -> bool {
        self.common.read::<u8>(register::STATUS) & status::NEEDS_RESET != 0
    }
}

/// Avvisa il dispositivo che una coda contiene nuove richieste.
#[derive(Clone, Copy, Debug)]
pub struct Notifier {
    registers: Registers,
    offset: usize,
    index: u16,
}

impl Notifier {
    pub fn notify(&self) {
        // L'avviso non deve superare la scrittura delle richieste.
        fence(Ordering::SeqCst);
        self.registers.write(self.offset, self.index);
    }
}
