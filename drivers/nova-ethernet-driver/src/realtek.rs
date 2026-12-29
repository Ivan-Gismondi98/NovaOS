//! Schede di rete Realtek: avvio e attese. Registri e code sono in `nova-realtek-ethernet`.

use core::time::Duration;

use nova_driver::Error;
use nova_ethernet::MAX_PACKET;
use nova_realtek_ethernet::{COUNT, Incoming, Outgoing, QUEUE_LENGTH};
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_rt::ipc::Event;

use crate::card::{Card, Events};
use crate::intel::wait_until;

const _: () = assert!(COUNT <= crate::card::COUNT);

const RESET_TIMEOUT: Duration = Duration::from_secs(1);
/// Attesa tra due controlli di una scheda che non può inviare gli interrupt usati da NOVA OS: durante l'uso, e quando
/// da un po' non passa niente.
const BUSY: Duration = Duration::from_millis(1);
const IDLE: Duration = Duration::from_millis(10);
/// Tempo dopo il quale la scheda è considerata a riposo.
const REST: Duration = Duration::from_millis(500);

pub(crate) struct RealtekCard {
    card: nova_realtek_ethernet::Card,
    address: [u8; 6],
    incoming: Incoming,
    outgoing: Outgoing,
    /// Assente se la scheda non può avvisare: va controllata spesso.
    interrupt: Option<Event>,
    /// Ultimo pacchetto passato.
    used: Duration,
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

impl RealtekCard {
    pub(crate) fn start(control: Control, device: u16) -> Result<Self, Error> {
        const UNKNOWN: Error = Error::Unusable("scheda di rete Realtek non supportata");
        let revision = control.read_configuration(8)? as u8;
        let mut regions = nova_realtek_ethernet::Card::REGIONS.into_iter();
        let found = regions.find_map(|region| control.map_registers(region).ok());
        let (start, length) =
            found.ok_or(Error::Unusable("registri della scheda di rete mancanti"))?;
        // SAFETY: i registri restano accessibili fino alla fine del programma.
        let registers = unsafe { Registers::new(start, length) };
        let card = nova_realtek_ethernet::Card::new(registers, device, revision).ok_or(UNKNOWN)?;
        // Prima di concedere memoria alla scheda, che il kernel può non aver ripristinato.
        card.stop();
        card.reset();
        if !wait_until(RESET_TIMEOUT, || card.is_reset())? {
            return Err(Error::TimedOut);
        }
        let address = card.address();

        let queue = || -> Result<(Registers, u64), Error> {
            let memory = control.map_memory(QUEUE_LENGTH)?;
            // SAFETY: la memoria resta accessibile fino alla fine del programma e la usa solo la sua coda.
            let shared = unsafe { Registers::new(memory.start, memory.length) };
            Ok((shared, memory.address))
        };
        let [incoming, outgoing] = [queue()?, queue()?];
        let interrupt = control.connect_interrupt(0).ok();
        let queues = (
            Incoming::new(incoming.0, incoming.1),
            Outgoing::new(outgoing.0, outgoing.1),
        );
        card.start(incoming.1, outgoing.1);
        card.acknowledge();
        if !card.is_connected() {
            card.negotiate();
        }
        Ok(Self {
            card,
            address,
            incoming: queues.0,
            outgoing: queues.1,
            interrupt,
            used: nova_rt::now(),
            _control: control,
        })
    }

    pub(crate) fn deadline(&self) -> Option<Duration> {
        if self.interrupt.is_some() {
            return None;
        }
        let now = nova_rt::now();
        let is_resting = now.saturating_sub(self.used) > REST;
        Some(now + if is_resting { IDLE } else { BUSY })
    }
}

impl Card for RealtekCard {
    fn address(&self) -> [u8; 6] {
        self.address
    }

    fn is_connected(&self) -> bool {
        self.card.is_connected()
    }

    fn events(&self) -> Events<'_> {
        let interrupt = self.interrupt.as_ref();
        [interrupt.map(|interrupt| &interrupt.0), None, None]
    }

    fn signaled(&mut self, _: usize) -> bool {
        self.card.acknowledge()
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Result<Option<usize>, Error> {
        let received = self.incoming.take(target);
        if received.is_some() {
            self.used = nova_rt::now();
        }
        Ok(received)
    }

    fn finish_receiving(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn has_room(&mut self) -> Result<bool, Error> {
        let has_room = self.outgoing.has_room();
        if self.outgoing.is_busy() {
            // Alcune versioni ignorano una richiesta che arriva mentre stanno finendo la precedente.
            self.card.send();
        }
        Ok(has_room)
    }

    fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        self.outgoing.push(packet);
        self.used = nova_rt::now();
        Ok(())
    }

    fn finish_sending(&mut self) {
        self.card.send();
    }
}
