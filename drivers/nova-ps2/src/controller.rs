//! Comandi del controller 8042 e dei due dispositivi collegati.

use crate::mouse::Model;

/// Le due porte del controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    /// Dati in arrivo e in partenza.
    Data,
    /// In lettura lo stato, in scrittura i comandi del controller.
    Command,
}

/// Accesso alle porte e al tempo.
pub trait Ports {
    type Error;

    fn read(&mut self, port: Port) -> Result<u8, Self::Error>;
    fn write(&mut self, port: Port, value: u8) -> Result<(), Self::Error>;
    /// Attende circa un millisecondo.
    fn pause(&mut self) -> Result<(), Self::Error>;
}

/// Bit dello stato.
mod status {
    pub(super) const HAS_DATA: u8 = 1 << 0;
    /// Il controller non ha ancora letto l'ultimo byte ricevuto.
    pub(super) const IS_BUSY: u8 = 1 << 1;
    pub(super) const FROM_MOUSE: u8 = 1 << 5;
    /// Byte perso o alterato durante il trasferimento.
    pub(super) const IS_WRONG: u8 = 0b11 << 6;
}

/// Comandi del controller.
mod command {
    pub(super) const READ_SETTINGS: u8 = 0x20;
    pub(super) const WRITE_SETTINGS: u8 = 0x60;
    pub(super) const DISABLE_MOUSE: u8 = 0xa7;
    pub(super) const ENABLE_MOUSE: u8 = 0xa8;
    pub(super) const DISABLE_KEYBOARD: u8 = 0xad;
    pub(super) const ENABLE_KEYBOARD: u8 = 0xae;
    /// Il prossimo byte va al mouse.
    pub(super) const TO_MOUSE: u8 = 0xd4;
}

/// Bit delle impostazioni del controller.
mod settings {
    pub(super) const INTERRUPTS: u8 = 0b11;
    pub(super) const STOPPED_DEVICES: u8 = 0b11 << 4;
    /// I codici dei tasti arrivano nella prima versione, qualunque sia quella della tastiera.
    pub(super) const TRANSLATED: u8 = 1 << 6;
}

/// Comandi dei dispositivi.
mod device {
    pub(super) const SET_RESOLUTION: u8 = 0xe8;
    pub(super) const IDENTIFY: u8 = 0xf2;
    pub(super) const SET_RATE: u8 = 0xf3;
    pub(super) const START: u8 = 0xf4;
    pub(super) const STOP: u8 = 0xf5;
    pub(super) const RESET: u8 = 0xff;
}

const ACCEPTED: u8 = 0xfa;
const REPEAT: u8 = 0xfe;
const TEST_PASSED: u8 = 0xaa;

/// Millisecondi concessi a ogni risposta. Un touchpad appena ripristinato può impiegare più di un secondo.
const COMMAND_TIME: u32 = 100;
const ANSWER_TIME: u32 = 200;
const RESET_TIME: u32 = 2000;
/// Byte rimasti da prima dell'avvio, al massimo: oltre, il controller non esiste.
const MAX_STALE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure<E> {
    Ports(E),
    /// Il controller non risponde.
    Silent,
}

impl<E> From<E> for Failure<E> {
    fn from(error: E) -> Self {
        Self::Ports(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Keyboard,
    Mouse,
}

/// Un byte in arrivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub source: Source,
    /// Assente se il trasferimento non è riuscito.
    pub value: Option<u8>,
}

pub struct Controller<P> {
    ports: P,
}

impl<P: Ports> Controller<P> {
    /// Prepara il controller, la tastiera e l'eventuale mouse, senza interrupt.
    pub fn start(ports: P) -> Result<(Self, Option<Model>), Failure<P::Error>> {
        let mut controller = Self { ports };
        controller.command(command::DISABLE_KEYBOARD)?;
        controller.command(command::DISABLE_MOUSE)?;
        controller.discard()?;
        controller.command(command::READ_SETTINGS)?;
        let found = controller.answer(COMMAND_TIME)?.ok_or(Failure::Silent)?;
        let wanted =
            found & !(settings::INTERRUPTS | settings::STOPPED_DEVICES) | settings::TRANSLATED;
        controller.command(command::WRITE_SETTINGS)?;
        controller.send(wanted)?;
        // Prima il mouse: intanto la tastiera, ferma, non confonde le risposte.
        controller.command(command::DISABLE_KEYBOARD)?;
        controller.command(command::ENABLE_MOUSE)?;
        let model = controller.start_mouse()?;
        controller.command(command::ENABLE_KEYBOARD)?;
        // Alcune tastiere interne non confermano, ma funzionano.
        controller.send(device::START)?;
        controller.answer(ANSWER_TIME)?;
        Ok((controller, model))
    }

    /// Il prossimo byte già arrivato.
    pub fn read(&mut self) -> Result<Option<Data>, P::Error> {
        let status = self.ports.read(Port::Command)?;
        if status & status::HAS_DATA == 0 {
            return Ok(None);
        }
        let value = self.ports.read(Port::Data)?;
        let source = if status & status::FROM_MOUSE == 0 {
            Source::Keyboard
        } else {
            Source::Mouse
        };
        let value = (status & status::IS_WRONG == 0).then_some(value);
        Ok(Some(Data { source, value }))
    }

    /// Riconosce il mouse e ne avvia i movimenti.
    fn start_mouse(&mut self) -> Result<Option<Model>, Failure<P::Error>> {
        if !self.stop_mouse()? {
            return Ok(None);
        }
        // Un touchpad può essere rimasto nella modalità scelta dal firmware.
        if self.tell_mouse(device::RESET)? {
            let result = self.answer(RESET_TIME)?;
            if result == Some(TEST_PASSED) {
                // Segue il modello, che si chiede di nuovo più avanti.
                self.answer(ANSWER_TIME)?;
            }
        }
        // Questa sequenza di frequenze, senza altri effetti, rivela chi ha la rotellina; la seconda, chi ha cinque
        // pulsanti.
        let mut model = Model::Plain;
        for (rates, expected) in [
            ([200, 100, 80], Model::Wheel),
            ([200, 200, 80], Model::FiveButtons),
        ] {
            for rate in rates {
                self.set(device::SET_RATE, rate)?;
            }
            if self.tell_mouse(device::IDENTIFY)?
                && self.answer(ANSWER_TIME)? == Some(expected.identifier())
            {
                model = expected;
            } else {
                break;
            }
        }
        // Cento volte al secondo, otto punti per millimetro.
        self.set(device::SET_RATE, 100)?;
        self.set(device::SET_RESOLUTION, 3)?;
        Ok(self.tell_mouse(device::START)?.then_some(model))
    }

    /// Ferma il mouse. Vero se risponde. Uno già in funzione può avere ancora movimenti da consegnare, che arrivano prima
    /// della risposta.
    fn stop_mouse(&mut self) -> Result<bool, Failure<P::Error>> {
        for _ in 0..2 {
            self.command(command::TO_MOUSE)?;
            self.send(device::STOP)?;
            for _ in 0..MAX_STALE {
                match self.answer(ANSWER_TIME)? {
                    Some(ACCEPTED) => return Ok(true),
                    Some(_) => {}
                    None => break,
                }
            }
        }
        Ok(false)
    }

    fn set(&mut self, command: u8, value: u8) -> Result<(), Failure<P::Error>> {
        if self.tell_mouse(command)? {
            self.tell_mouse(value)?;
        }
        Ok(())
    }

    /// Invia un byte al mouse. Vero se lo accetta.
    fn tell_mouse(&mut self, value: u8) -> Result<bool, Failure<P::Error>> {
        for _ in 0..2 {
            self.command(command::TO_MOUSE)?;
            self.send(value)?;
            match self.answer(ANSWER_TIME)? {
                Some(ACCEPTED) => return Ok(true),
                Some(REPEAT) => {}
                _ => return Ok(false),
            }
        }
        Ok(false)
    }

    /// Elimina ciò che è arrivato prima.
    fn discard(&mut self) -> Result<(), Failure<P::Error>> {
        for _ in 0..MAX_STALE {
            if self.read()?.is_none() {
                return Ok(());
            }
        }
        Err(Failure::Silent)
    }

    fn command(&mut self, value: u8) -> Result<(), Failure<P::Error>> {
        self.write(Port::Command, value)
    }

    fn send(&mut self, value: u8) -> Result<(), Failure<P::Error>> {
        self.write(Port::Data, value)
    }

    fn write(&mut self, port: Port, value: u8) -> Result<(), Failure<P::Error>> {
        for _ in 0..COMMAND_TIME {
            if self.ports.read(Port::Command)? & status::IS_BUSY == 0 {
                return Ok(self.ports.write(port, value)?);
            }
            self.ports.pause()?;
        }
        Err(Failure::Silent)
    }

    /// Attende un byte per questi millisecondi. Uno alterato conta come nessuna risposta.
    fn answer(&mut self, time: u32) -> Result<Option<u8>, P::Error> {
        for _ in 0..time {
            if let Some(data) = self.read()? {
                return Ok(data.value);
            }
            self.ports.pause()?;
        }
        Ok(None)
    }
}
