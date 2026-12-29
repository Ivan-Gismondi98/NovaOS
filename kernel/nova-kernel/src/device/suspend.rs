//! I dispositivi durante la sospensione del computer, che azzera la loro configurazione.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use nova_abi::CallError;
use nova_hal::Lock;
use nova_pci::SuspendedConfiguration;

use super::{DEVICES, Device, slots, with_configuration};
use crate::isolation;

/// Vero mentre nessun programma può prendere un dispositivo.
static SUSPENDING: AtomicBool = AtomicBool::new(false);

/// Collegamento che avvisa quando cambia il contenuto del suo alloggiamento.
pub(super) struct Notifier {
    pub(super) bridge: Arc<Device>,
    pub(super) entry: u16,
    pub(super) number: usize,
}

pub(super) static NOTIFIERS: Lock<Vec<Notifier>> = Lock::new(Vec::new());

pub(super) fn is_suspending() -> bool {
    SUSPENDING.load(Ordering::SeqCst)
}

/// Configurazione di tutti i dispositivi. Finché esiste nessuno può usarli.
pub(crate) struct Suspended(Vec<SuspendedConfiguration>);

impl Suspended {
    /// Errore se un programma usa ancora un dispositivo: perderebbe il proprio lavoro senza saperlo.
    pub(crate) fn new() -> Result<Self, CallError> {
        if SUSPENDING.swap(true, Ordering::SeqCst) {
            return Err(CallError::Busy);
        }
        let mut suspended = Self(Vec::new());
        let mut devices = DEVICES.lock();
        let Some(devices) = devices.as_mut() else {
            return Ok(suspended);
        };
        for device in &devices.list {
            if device.in_use.load(Ordering::SeqCst) || device.lost.load(Ordering::SeqCst) {
                println!("Sospensione rifiutata: {} in uso", device.function.address);
                return Err(CallError::Busy);
            }
        }
        // Nell'ordine in cui sono stati trovati: i collegamenti prima di ciò a cui portano.
        // Il controller PS/2 non è sul bus: il suo indirizzo, che non esiste, porterebbe alla configurazione di un altro.
        for device in devices.list.iter().filter(|device| device.ports.is_none()) {
            let saved = SuspendedConfiguration::read(&mut devices.configuration, &device.function);
            suspended.0.extend(saved);
        }
        Ok(suspended)
    }

    /// Da chiamare dopo il risveglio.
    pub(crate) fn restore(self) {
        for saved in &self.0 {
            if !with_configuration(|configuration| saved.restore(configuration)) {
                println!("Dispositivo assente dopo il risveglio: {saved:?}");
            }
        }
        isolation::resume();
        for device in DEVICES.lock().iter().flat_map(|devices| &devices.list) {
            device.clean.store(false, Ordering::Relaxed);
            // La scheda grafica ha perso l'immagine del firmware.
            *device.screen.lock() = None;
        }
        for Notifier {
            bridge,
            entry,
            number,
        } in &*NOTIFIERS.lock()
        {
            let connected = bridge
                .prepare_interrupts()
                .and_then(|()| bridge.connect_interrupt(*entry, *number));
            if let Err(error) = connected {
                println!("Alloggiamento senza avvisi dopo il risveglio: {error:?}");
            }
        }
        // Qualcosa può essere stato tolto o collegato nel frattempo.
        slots::wake();
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        SUSPENDING.store(false, Ordering::SeqCst);
    }
}
