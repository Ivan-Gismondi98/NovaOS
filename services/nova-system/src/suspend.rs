//! Sospensione del computer: chi la può chiedere, che cosa si ferma prima e che cosa riparte dopo.
//!
//! La memoria resta accesa, i dispositivi no. Quindi prima si nascondono le finestre, poi i driver lasciano i
//! dispositivi, e solo allora il kernel sospende il computer. Al risveglio, o se qualcosa lo ha impedito, i driver
//! ripartono e lo schermo resta bloccato.

use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_rt::CallError;
use nova_session_door::Suspension;

use crate::lock::Lock;
use crate::{Problem, System, signals};

/// Il kernel ripristina un dispositivo poco dopo la fine del suo driver.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(10);

impl System<'_> {
    /// Vero se la sessione può sospendere il computer. Senza una password non potrebbe poi sbloccare lo schermo.
    pub(crate) fn can_suspend(&self, lock: &Lock) -> bool {
        let is_supported = self.base.clock.as_ref().is_some_and(|machine| {
            // Un errore equivale a un computer che non lo prevede.
            nova_rt::can_suspend(machine).unwrap_or_default()
        });
        // Il driver USB non sa ritrovare i propri dischi.
        is_supported && lock.can_lock() && !self.base.disk.is_usb && self.base.devices.can_suspend()
    }

    /// Risposta a chi vuole sospendere il computer.
    pub(crate) fn judge_suspension(&self, lock: &Lock, is_question: bool) -> Suspension {
        if !self.can_suspend(lock) {
            Suspension::Unavailable
        } else if !is_question && self.external.has_disks() {
            Suspension::ExternalDisk
        } else {
            Suspension::Accepted
        }
    }

    /// Blocca lo schermo, sospende il computer e ritorna dopo il risveglio.
    pub(crate) fn suspend(&mut self, lock: &mut Lock, name: &str) -> Result<(), Problem> {
        if !lock.hide(self)? {
            return Ok(());
        }
        let audit = &mut self.services.audit;
        audit.record("sospensione-chiesta", name, Outcome::Success);
        self.services.say_goodnight(&self.base)?;
        self.base.devices.suspend()?;
        let result = self.fall_asleep();
        // Fino a qui nessuno deve leggere un file: i dischi non rispondono.
        self.base.devices.resume()?;
        self.services.woken();
        let audit = &mut self.services.audit;
        match result {
            Ok(()) => {
                audit.record("computer-risvegliato", "sistema", Outcome::Success);
                self.services.signals.send(signals::WOKEN);
            }
            Err(error) => {
                log!("Computer non sospeso: {error:?}");
                audit.record("computer-risvegliato", "sistema", Outcome::Failure);
            }
        }
        Ok(())
    }

    fn fall_asleep(&self) -> Result<(), CallError> {
        let machine = self.base.clock.as_ref().ok_or(CallError::Unavailable)?;
        let end = nova_rt::now() + RELEASE_TIMEOUT;
        loop {
            match nova_rt::suspend(machine) {
                Err(CallError::Busy) if nova_rt::now() < end => nova_rt::sleep(RETRY)?,
                result => return result,
            }
        }
    }
}
