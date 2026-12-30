//! Driver della scheda.

use std::time::Duration;

use nova_ethernet::{Broken, HEADER};
use nova_ethernet_port::Port;
use nova_radio::{
    DESCRIBE, Description, Envelope, MAX_FRAME, OPEN, PROTOCOL, SET_ADDRESS, TUNE, reply,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, Received};
use nova_wifi::{HighRates, Reception};

/// Il driver risponde subito. Se si blocca viene sostituito.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(3));
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Tempo concesso al driver per notare la fine del servizio precedente.
const BUSY: Duration = Duration::from_secs(1);

/// Radio pronta. Dopo un errore si lascia, e se ne chiede un'altra.
pub(crate) struct Radio {
    channel: Channel,
    port: Port,
    pub(crate) address: [u8; 6],
    pub(crate) channels: Vec<u8>,
    pub(crate) high_rates: Option<HighRates>,
    tuned: Option<u8>,
    own: Option<[u8; 6]>,
}

impl Radio {
    pub(crate) fn open(channel: Channel) -> Option<Self> {
        let mut data = [0; Description::MAX_LENGTH];
        let received = ask(&channel, DESCRIBE, &[], &mut data)?;
        let description = Description::decode(&data[..received.length])
            .filter(|_| received.kind == reply::DESCRIPTION)?;
        let end = nova_rt::now() + BUSY;
        let port = loop {
            let received = ask(&channel, OPEN, &[], &mut [])?;
            match received.kind {
                reply::OPENED => break Port::join(received.handles)?,
                reply::BUSY if nova_rt::now() < end => {
                    nova_rt::sleep(Duration::from_millis(5)).ok()?;
                }
                _ => return None,
            }
        };
        Some(Self {
            address: description.address,
            channels: description.channels.into(),
            high_rates: description.high_rates.map(|it| HighRates {
                streams: it.streams,
                has_short_interval: it.has_short_interval,
                aggregation: it.aggregation,
            }),
            channel,
            port,
            tuned: None,
            own: None,
        })
    }

    /// Oggetti da attendere: messaggi arrivati e fine del driver.
    pub(crate) fn objects(&self) -> [&Handle; 2] {
        [self.port.event(), &self.channel.0]
    }

    /// Il driver non invia messaggi di sua iniziativa, ma quando si ferma il canale si chiude.
    pub(crate) fn is_alive(&self) -> bool {
        self.channel.receive(&mut [], NOW).err() == Some(CallError::TimedOut)
    }

    /// Falso se la radio non risponde più.
    pub(crate) fn tune(&mut self, channel: u8) -> bool {
        if self.tuned == Some(channel) {
            return true;
        }
        // I messaggi già consegnati sono per il canale di prima: il driver li trasmette prima di cambiare.
        let is_tuned = self.port.notify().is_ok()
            && ask(&self.channel, TUNE, &[channel], &mut [])
                .is_some_and(|received| received.kind == reply::TUNED);
        self.tuned = Some(channel);
        is_tuned
    }

    /// Indirizzo a cui la scheda risponde. Falso se la radio non risponde più.
    pub(crate) fn set_address(&mut self, address: [u8; 6]) -> bool {
        if self.own == Some(address) {
            return true;
        }
        // Come per il canale, i messaggi già consegnati partono prima.
        let is_changed = self.port.notify().is_ok()
            && ask(&self.channel, SET_ADDRESS, &address, &mut [])
                .is_some_and(|received| received.kind == reply::MOVED);
        self.own = Some(address);
        is_changed
    }

    /// Consegna a `use_frame` i messaggi arrivati, al massimo `limit`. Restituisce quanti erano.
    pub(crate) fn receive(
        &mut self,
        limit: usize,
        mut use_frame: impl FnMut(&[u8], Reception),
    ) -> Result<usize, Broken> {
        let mut data = [0; Envelope::MAX_LENGTH];
        let mut count = 0;
        while count < limit
            && let Some(length) = self.port.receive(&mut data)?
        {
            count += 1;
            let (envelope, frame) = Envelope::decode(&data[..length]).ok_or(Broken)?;
            let reception = Reception {
                channel: envelope.channel,
                signal: envelope.signal,
            };
            use_frame(frame, reception);
        }
        Ok(count)
    }

    pub(crate) fn has_room(&self) -> Result<bool, Broken> {
        self.port.has_room()
    }

    /// Trasmette sul canale scelto con [`Self::tune`]. Deve esserci posto.
    pub(crate) fn send(&mut self, frame: &[u8]) -> Result<(), Broken> {
        let channel = self.tuned.ok_or(Broken)?;
        let envelope = Envelope { channel, signal: 0 };
        let data = [&envelope.encode()[..], frame].concat();
        if frame.len() > MAX_FRAME || data.len() < HEADER {
            return Ok(());
        }
        self.port.send(&data).map(drop)
    }

    pub(crate) fn notify(&mut self) -> Result<(), CallError> {
        self.port.notify()
    }
}

fn ask(channel: &Channel, kind: u32, data: &[u8], answer: &mut [u8]) -> Option<Received> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data,
        ..Message::default()
    };
    channel
        .send(&mut message, TIMEOUT)
        .and_then(|()| channel.receive(answer, TIMEOUT))
        .ok()
        .filter(|received| received.protocol == PROTOCOL)
}
