//! Code di pacchetti tra programmi: byte con i loro confini, e handle. Vedere [`Call::CreateQueue`].

use core::ptr;

use nova_abi::{Call, CallError, RECORD_VERSION, RecordHeader, Rights};

pub use nova_abi::{MAX_NOTE, MAX_RECORD, MAX_RECORD_HANDLES, QUEUE_CAPACITY};

use crate::call;
use crate::ipc::Handle;

/// Capo da cui si prendono i pacchetti. La coda si chiude quando scompaiono tutti gli handle dell'altro.
#[derive(Debug)]
pub struct Taker(pub Handle);

/// Capo in cui si inviano.
#[derive(Debug)]
pub struct Sender(pub Handle);

pub fn create() -> Result<(Taker, Sender), CallError> {
    let mut numbers = [0_u64; 2];
    let address = ptr::from_mut(&mut numbers).addr() as u64;
    // SAFETY: il kernel scrive soltanto i due numeri.
    unsafe { call(Call::CreateQueue as u64, [address, 0, 0]) }?;
    match numbers.map(Handle::from_raw) {
        [Some(taker), Some(sender)] => Ok((Taker(taker), Sender(sender))),
        _ => Err(CallError::Handle),
    }
}

const COMMON: Rights = Rights(Rights::TRANSFER.0 | Rights::WAIT.0 | Rights::DUPLICATE.0);

/// Come prendere un pacchetto più lungo dello spazio disponibile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Il resto va perduto.
    Whole,
    /// Il resto si legge con la prossima chiamata.
    Partial,
    /// Il pacchetto resta dov'è: nota e handle non si ricevono.
    Peek,
}

/// Ciò che è arrivato, all'inizio dello spazio passato a [`Taker::try_take`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub length: usize,
    /// Byte che il pacchetto conteneva.
    pub whole: usize,
    pub note: usize,
    pub handles: usize,
}

impl Taker {
    /// Altro handle per lo stesso capo.
    pub fn try_clone(&self) -> Result<Self, CallError> {
        self.0.duplicate(COMMON | Rights::RECEIVE).map(Self)
    }

    /// Prende il primo pacchetto. Se non ce ne sono l'errore è [`CallError::Busy`], o [`CallError::Closed`] se nessuno
    /// può più inviarne. Gli handle arrivano nei primi posti di `handles`, che devono essere vuoti.
    pub fn try_take(
        &self,
        data: &mut [u8],
        note: &mut [u8],
        handles: &mut [Option<Handle>],
        reading: Reading,
    ) -> Result<Taken, CallError> {
        assert!(handles.iter().all(Option::is_none), "posti occupati");
        let mut header = RecordHeader {
            version: RECORD_VERSION,
            flags: match reading {
                Reading::Whole => 0,
                Reading::Partial => RecordHeader::KEEP_REST,
                Reading::Peek => RecordHeader::PEEK,
            },
            data: data.as_mut_ptr().addr() as u64,
            length: data.len() as u64,
            note: note.as_mut_ptr().addr() as u64,
            note_length: note.len() as u64,
            // Un handle assente vale zero, e quelli scritti dal kernel non lo sono mai.
            handles: handles.as_mut_ptr().addr() as u64,
            handle_count: handles.len() as u64,
        }
        .to_bytes();
        let arguments = [self.0.raw(), header.as_mut_ptr().addr() as u64, 0];
        // SAFETY: il kernel scrive soltanto nelle parti indicate, che appartengono a chi chiama. `Option<Handle>` ha la
        // forma di un numero: `Handle` contiene solo un `NonZeroU64`.
        let whole = unsafe { call(Call::TakeRecord as u64, arguments) }?;
        let header = RecordHeader::from_bytes(&header);
        Ok(Taken {
            length: header.length as usize,
            whole: whole as usize,
            note: header.note_length as usize,
            handles: header.handle_count as usize,
        })
    }
}

impl Sender {
    /// Altro handle per lo stesso capo.
    pub fn try_clone(&self) -> Result<Self, CallError> {
        self.0.duplicate(COMMON | Rights::SEND).map(Self)
    }

    /// Aggiunge un pacchetto. Se non c'è posto l'errore è [`CallError::Busy`]; se nessuno può più riceverlo,
    /// [`CallError::Closed`]. Gli handle passano a chi riceve; con un errore restano al loro posto.
    pub fn try_send(
        &self,
        data: &[u8],
        note: &[u8],
        handles: &mut [Option<Handle>],
    ) -> Result<(), CallError> {
        assert!(handles.iter().all(Option::is_some), "manca un handle");
        let header = RecordHeader {
            version: RECORD_VERSION,
            flags: 0,
            data: data.as_ptr().addr() as u64,
            length: data.len() as u64,
            note: note.as_ptr().addr() as u64,
            note_length: note.len() as u64,
            handles: handles.as_mut_ptr().addr() as u64,
            handle_count: handles.len() as u64,
        }
        .to_bytes();
        let arguments = [self.0.raw(), header.as_ptr().addr() as u64, 0];
        // SAFETY: come sopra. Con un errore il kernel può cambiare i numeri degli handle, che restano validi.
        unsafe { call(Call::SendRecord as u64, arguments) }?;
        for handle in handles {
            // Non sono più di questo programma: non vanno chiusi.
            core::mem::forget(handle.take());
        }
        Ok(())
    }
}
