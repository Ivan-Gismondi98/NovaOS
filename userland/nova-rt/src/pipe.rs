//! Flussi di byte tra programmi, per esempio l'uscita di uno e l'ingresso di un altro.

use core::ptr;

use nova_abi::{Call, CallError, Rights};

use crate::call;
use crate::ipc::{Handle, wait};

/// Capo da cui si legge. Il flusso si chiude quando scompaiono tutti gli handle dell'altro.
#[derive(Debug)]
pub struct Reader(pub Handle);

/// Capo in cui si scrive.
#[derive(Debug)]
pub struct Writer(pub Handle);

pub fn create() -> Result<(Reader, Writer), CallError> {
    let mut numbers = [0_u64; 2];
    let address = ptr::from_mut(&mut numbers).addr() as u64;
    // SAFETY: il kernel scrive soltanto i due numeri.
    unsafe { call(Call::CreatePipe as u64, [address, 0, 0]) }?;
    match numbers.map(Handle::from_raw) {
        [Some(reader), Some(writer)] => Ok((Reader(reader), Writer(writer))),
        _ => Err(CallError::Handle),
    }
}

const COMMON: Rights = Rights(Rights::TRANSFER.0 | Rights::WAIT.0 | Rights::DUPLICATE.0);

impl Reader {
    /// Altro handle per lo stesso capo.
    pub fn try_clone(&self) -> Result<Self, CallError> {
        self.0.duplicate(COMMON | Rights::RECEIVE).map(Self)
    }

    /// Attende almeno un byte. Restituisce quanti ne ha letti, zero se nessuno può più scriverne o se
    /// `target` è vuoto.
    pub fn read(&self, target: &mut [u8]) -> Result<usize, CallError> {
        loop {
            match self.try_read(target) {
                Err(CallError::Busy) => wait(&[&self.0], None)?,
                other => return other,
            };
        }
    }

    /// Come [`Self::read`], ma se non ci sono byte restituisce [`CallError::Busy`].
    pub fn try_read(&self, target: &mut [u8]) -> Result<usize, CallError> {
        if target.is_empty() {
            return Ok(0);
        }
        let arguments = [
            self.0.raw(),
            target.as_mut_ptr().addr() as u64,
            target.len() as u64,
        ];
        // SAFETY: il kernel scrive soltanto in `target`.
        match unsafe { call(Call::ReadPipe as u64, arguments) } {
            Ok(count) => Ok(count as usize),
            Err(CallError::Closed) => Ok(0),
            Err(error) => Err(error),
        }
    }
}

impl Writer {
    /// Altro handle per lo stesso capo.
    pub fn try_clone(&self) -> Result<Self, CallError> {
        self.0.duplicate(COMMON | Rights::SEND).map(Self)
    }

    /// Attende che almeno un byte trovi posto e restituisce quanti ne ha scritti. Se nessuno può più
    /// leggerli l'errore è [`CallError::Closed`].
    pub fn write(&self, source: &[u8]) -> Result<usize, CallError> {
        loop {
            match self.try_write(source) {
                Err(CallError::Busy) => wait(&[&self.0], None)?,
                other => return other,
            };
        }
    }

    /// Come [`Self::write`], ma se non c'è posto restituisce [`CallError::Busy`].
    pub fn try_write(&self, source: &[u8]) -> Result<usize, CallError> {
        if source.is_empty() {
            return Ok(0);
        }
        let arguments = [
            self.0.raw(),
            source.as_ptr().addr() as u64,
            source.len() as u64,
        ];
        // SAFETY: il kernel legge soltanto `source`.
        let count = unsafe { call(Call::WritePipe as u64, arguments) }?;
        Ok(count as usize)
    }
}
