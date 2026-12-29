//! Client conservati mentre il computer è sospeso.
//!
//! Il driver lascia il dispositivo e termina. Prima mette i canali dei client nella coda di un canale del gestore, che la
//! consegna al driver avviato al risveglio: ai client sembra che il dispositivo abbia risposto con ritardo.

use core::array;
use core::time::Duration;

use nova_driver_manifest::{CLIENT, PROTOCOL};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, MAX_HANDLES};

use crate::{Driver, Error, MAX_CLIENTS};

/// Byte di ciò che un driver ricorda di un client.
pub const MAX_STATE: usize = 24;
const RECORD: usize = 1 + MAX_STATE;
/// Client in un messaggio: ognuno ha al massimo due handle. La coda di un canale ne contiene così abbastanza.
const TOGETHER: usize = MAX_HANDLES / 2;
const QUEUE: usize = 8;
const _: () = assert!(QUEUE * TOGETHER >= MAX_CLIENTS);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Ciò che serve per servire di nuovo un client.
#[derive(Debug)]
pub struct Saved {
    pub state: [u8; MAX_STATE],
    pub handle: Option<Handle>,
}

/// Mette da parte i client che il driver sa ritrovare. Gli altri vedranno chiudersi il canale.
pub(crate) fn save<D: Driver>(
    driver: &mut D,
    clients: &mut [Option<Channel>; MAX_CLIENTS],
    shelf: &Channel,
) -> Result<(), Error> {
    let mut saved = clients
        .iter_mut()
        .enumerate()
        .filter_map(|(index, client)| {
            let saved = client.is_some().then(|| driver.save(index)).flatten()?;
            Some((client.take()?, saved))
        });
    loop {
        let mut data = [0; TOGETHER * RECORD];
        let mut handles = [const { None }; MAX_HANDLES];
        let (mut length, mut count) = (0, 0);
        for (client, saved) in saved.by_ref().take(TOGETHER) {
            data[length] = saved.handle.is_some().into();
            data[length + 1..length + RECORD].copy_from_slice(&saved.state);
            length += RECORD;
            for handle in [Some(client.0), saved.handle].into_iter().flatten() {
                handles[count] = Some(handle);
                count += 1;
            }
        }
        if length == 0 {
            return Ok(());
        }
        let mut message = Message {
            protocol: PROTOCOL,
            kind: CLIENT,
            data: &data[..length],
            handles,
        };
        shelf.send(&mut message, NOW)?;
    }
}

/// Riprende i client messi da parte dal driver precedente.
pub(crate) fn restore<D: Driver>(
    driver: &mut D,
    clients: &mut [Option<Channel>; MAX_CLIENTS],
    shelf: &Channel,
) -> Result<(), Error> {
    loop {
        let mut data = [0; TOGETHER * RECORD];
        let received = match shelf.receive(&mut data, NOW) {
            Ok(received) if (received.protocol, received.kind) == (PROTOCOL, CLIENT) => received,
            Err(CallError::Closed | CallError::TimedOut) => return Ok(()),
            Ok(_) => return Err(Error::Protocol),
            Err(error) => return Err(error.into()),
        };
        let mut handles = received.handles.into_iter().flatten();
        let (records, _) = data[..received.length].as_chunks::<RECORD>();
        for record in records {
            let client = handles.next().ok_or(Error::Protocol)?;
            let handle = if record[0] == 0 { None } else { handles.next() };
            let saved = Saved {
                state: array::from_fn(|index| record[index + 1]),
                handle,
            };
            let index = clients.iter().position(Option::is_none);
            let index = index.ok_or(Error::Protocol)?;
            if driver.restore(index, saved)? {
                clients[index] = Some(Channel(client));
            } else {
                driver.disconnect(index)?;
            }
        }
    }
}
