//! Handle, eventi e canali.

use core::num::NonZeroU64;
use core::ptr;
use core::time::Duration;

use nova_abi::{Call, CallError, FOREVER, MAX_HANDLES, MESSAGE_VERSION, MessageHeader, Rights};

use crate::call;

/// Handle di un oggetto del kernel, chiuso insieme a questo valore.
#[derive(Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Handle(NonZeroU64);

impl Handle {
    /// `None` se il numero è zero, che non è mai un handle. Un numero errato non è pericoloso per
    /// la memoria: le chiamate lo rifiutano.
    #[must_use]
    pub fn from_raw(number: u64) -> Option<Self> {
        NonZeroU64::new(number).map(Self)
    }

    #[must_use]
    pub fn raw(&self) -> u64 {
        self.0.get()
    }

    /// Crea un handle revocabile per lo stesso oggetto, con diritti uguali o minori.
    pub fn duplicate(&self, rights: Rights) -> Result<Self, CallError> {
        let number = simple(Call::Duplicate, self.raw(), rights.0.into())?;
        Self::from_raw(number).ok_or(CallError::Handle)
    }

    /// Toglie valore a tutti gli handle derivati da questo, in ogni processo.
    pub fn revoke_derived(&self) -> Result<(), CallError> {
        simple(Call::Revoke, self.raw(), 0).map(drop)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Un handle già revocato si chiude comunque: non c'è altro da fare in caso di errore.
        let _ = simple(Call::Close, self.raw(), 0);
    }
}

/// Chiamata che non usa memoria del programma.
pub(crate) fn simple(number: Call, first: u64, second: u64) -> Result<u64, CallError> {
    // SAFETY: chi la usa sceglie solo chiamate che non leggono né tolgono memoria.
    unsafe { call(number as u64, [first, second, 0]) }
}

pub(crate) fn nanoseconds(timeout: Option<Duration>) -> u64 {
    timeout.map_or(FOREVER, |timeout| {
        u64::try_from(timeout.as_nanos()).unwrap_or(FOREVER)
    })
}

/// Numero massimo di oggetti per [`wait`].
pub const SHORT_WAIT: usize = 64;

/// Attende che uno degli oggetti sia pronto e ne restituisce la posizione: un evento segnalato, un
/// canale con messaggi o chiuso dall'altra parte. Accetta al massimo [`SHORT_WAIT`] oggetti; senza
/// `timeout` attende per sempre.
pub fn wait(handles: &[&Handle], timeout: Option<Duration>) -> Result<usize, CallError> {
    wait_with(&mut [0; SHORT_WAIT], handles, timeout)
}

/// Come [`wait`], per un numero di oggetti fino a [`MAX_WAIT`](crate::MAX_WAIT). `numbers` ha almeno un posto per
/// ognuno: chi ne attende molti lo tiene fuori dallo stack, che in alcuni programmi è di poche pagine.
pub fn wait_with(
    numbers: &mut [u64],
    handles: &[&Handle],
    timeout: Option<Duration>,
) -> Result<usize, CallError> {
    let list = numbers
        .get_mut(..handles.len())
        .ok_or(CallError::Argument)?;
    for (number, handle) in list.iter_mut().zip(handles) {
        *number = handle.raw();
    }
    let arguments = [
        list.as_ptr().addr() as u64,
        list.len() as u64,
        nanoseconds(timeout),
    ];
    // SAFETY: il kernel legge soltanto l'elenco.
    unsafe { call(Call::Wait as u64, arguments) }.map(|index| index as usize)
}

/// Segnale tra processi. Ogni segnale fa finire una sola attesa.
#[derive(Debug)]
pub struct Event(pub Handle);

impl Event {
    pub fn new() -> Result<Self, CallError> {
        let number = simple(Call::CreateEvent, 0, 0)?;
        Handle::from_raw(number).map(Self).ok_or(CallError::Handle)
    }

    pub fn signal(&self) -> Result<(), CallError> {
        simple(Call::Signal, self.0.raw(), 0).map(drop)
    }
}

/// Capo di un canale. Quando un capo si chiude, l'altro riceve i messaggi già inviati e poi
/// [`CallError::Closed`].
#[derive(Debug)]
pub struct Channel(pub Handle);

/// Messaggio da inviare.
#[derive(Debug, Default)]
pub struct Message<'a> {
    /// Protocollo e versione, concordati tra i due programmi.
    pub protocol: u32,
    pub kind: u32,
    pub data: &'a [u8],
    /// Handle da consegnare al destinatario.
    pub handles: [Option<Handle>; MAX_HANDLES],
}

/// Messaggio ricevuto. I dati sono all'inizio dello spazio passato a [`Channel::receive`].
#[derive(Debug)]
pub struct Received {
    pub protocol: u32,
    pub kind: u32,
    pub length: usize,
    /// Processo che lo ha inviato, garantito dal kernel.
    pub sender: u64,
    pub handles: [Option<Handle>; MAX_HANDLES],
}

impl Channel {
    pub fn pair() -> Result<[Self; 2], CallError> {
        let mut numbers = [0_u64; 2];
        let address = ptr::from_mut(&mut numbers).addr() as u64;
        // SAFETY: il kernel scrive soltanto i due numeri.
        unsafe { call(Call::CreateChannel as u64, [address, 0, 0]) }?;
        match numbers.map(Handle::from_raw) {
            [Some(first), Some(second)] => Ok([Self(first), Self(second)]),
            _ => Err(CallError::Handle),
        }
    }

    /// Invia un messaggio, attendendo se la coda è piena. In caso di errore gli handle restano in
    /// `message`.
    pub fn send(
        &self,
        message: &mut Message<'_>,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut header = MessageHeader {
            version: MESSAGE_VERSION,
            data: message.data.as_ptr().addr() as u64,
            length: message.data.len() as u64,
            protocol: message.protocol,
            kind: message.kind,
            ..MessageHeader::default()
        };
        let mut count = 0;
        for handle in message.handles.iter().flatten() {
            header.handles[count] = handle.raw();
            count += 1;
        }
        header.handle_count = count as u32;
        let result = self.exchange(Call::Send, &mut header, timeout);

        // Consegnati, oppure restituiti dal kernel con i numeri scritti nell'intestazione: in
        // entrambi i casi quelli vecchi non vanno chiusi qui.
        let mut returned = header.handles.into_iter();
        for slot in &mut message.handles {
            let Some(old) = slot.take() else {
                continue;
            };
            core::mem::forget(old);
            if result.is_err() {
                *slot = returned.next().and_then(Handle::from_raw);
            }
        }
        result
    }

    /// Riceve un messaggio, attendendo se non ce ne sono.
    pub fn receive(
        &self,
        buffer: &mut [u8],
        timeout: Option<Duration>,
    ) -> Result<Received, CallError> {
        let mut header = MessageHeader {
            version: MESSAGE_VERSION,
            handle_count: MAX_HANDLES as u32,
            data: buffer.as_mut_ptr().addr() as u64,
            length: buffer.len() as u64,
            ..MessageHeader::default()
        };
        self.exchange(Call::Receive, &mut header, timeout)?;
        Ok(Received {
            protocol: header.protocol,
            kind: header.kind,
            length: header.length as usize,
            sender: header.sender,
            handles: header.handles.map(Handle::from_raw),
        })
    }

    fn exchange(
        &self,
        number: Call,
        header: &mut MessageHeader,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let address = ptr::from_mut(header).addr() as u64;
        // SAFETY: l'intestazione indica dati prestati per tutta la chiamata, scrivibili se si
        // riceve.
        unsafe { call(number as u64, [self.0.raw(), address, nanoseconds(timeout)]) }.map(drop)
    }
}
