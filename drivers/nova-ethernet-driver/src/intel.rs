//! Schede di rete Intel: avvio e attese. Registri e code sono in `nova-intel-ethernet`.

use core::time::Duration;

use nova_driver::Error;
use nova_ethernet::MAX_PACKET;
use nova_intel_ethernet::{COUNT, Incoming, Model, Outgoing, QUEUE_LENGTH, REGION};
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_rt::ipc::Event;

use crate::card::{Card, Events};

const _: () = assert!(COUNT <= crate::card::COUNT);

const POLL: Duration = Duration::from_millis(1);
const RESET_DELAY: Duration = Duration::from_millis(10);
const RESET_TIMEOUT: Duration = Duration::from_secs(1);
/// Tempo concesso a ciò che di solito è immediato.
const TIMEOUT: Duration = Duration::from_millis(100);

pub(crate) struct IntelCard {
    card: nova_intel_ethernet::Card,
    address: [u8; 6],
    incoming: Incoming,
    outgoing: Outgoing,
    /// Fine dei pacchetti pronti a partire.
    tail: usize,
    interrupt: Event,
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

/// Falso se la condizione non si è avverata in tempo.
pub(crate) fn wait_until(
    timeout: Duration,
    mut condition: impl FnMut() -> bool,
) -> Result<bool, Error> {
    let end = nova_rt::now() + timeout;
    while !condition() {
        if nova_rt::now() >= end {
            return Ok(false);
        }
        nova_rt::sleep(POLL)?;
    }
    Ok(true)
}

impl IntelCard {
    pub(crate) fn start(control: Control, model: Model) -> Result<Self, Error> {
        let (start, length) = control.map_registers(REGION)?;
        // SAFETY: i registri restano accessibili fino alla fine del programma.
        let registers = unsafe { Registers::new(start, length) };
        let card = nova_intel_ethernet::Card::new(registers, model)
            .ok_or(Error::Unusable("registri della scheda di rete mancanti"))?;
        // Prima di concedere memoria alla scheda, che il kernel può non aver ripristinato. Il ripristino la
        // ferma anche se non ha concluso in tempo.
        card.stop();
        wait_until(TIMEOUT, || card.is_stopped())?;
        card.reset();
        nova_rt::sleep(RESET_DELAY)?;
        if !wait_until(RESET_TIMEOUT, || card.is_reset())? {
            return Err(Error::TimedOut);
        }
        // Alcune schede non lo segnalano: conta che poi l'indirizzo ci sia.
        wait_until(TIMEOUT, || card.is_loaded())?;
        let address = card
            .address()
            .ok_or(Error::Unusable("scheda di rete senza indirizzo"))?;

        let queue = || -> Result<(Registers, u64), Error> {
            let memory = control.map_memory(QUEUE_LENGTH)?;
            // SAFETY: la memoria resta accessibile fino alla fine del programma e la usa solo la sua coda.
            let shared = unsafe { Registers::new(memory.start, memory.length) };
            Ok((shared, memory.address))
        };
        let [incoming, outgoing] = [queue()?, queue()?];
        let interrupt = control.connect_interrupt(0)?;
        card.start(incoming.1, outgoing.1);
        if !wait_until(TIMEOUT, || card.is_started())? {
            return Err(Error::TimedOut);
        }
        let incoming = Incoming::new(incoming.0, incoming.1);
        card.offer(incoming.tail());
        card.acknowledge();
        if !card.is_connected() {
            card.negotiate();
        }
        Ok(Self {
            card,
            address,
            incoming,
            outgoing: card.outgoing(outgoing.0, outgoing.1),
            tail: 0,
            interrupt,
            _control: control,
        })
    }
}

impl Card for IntelCard {
    fn address(&self) -> [u8; 6] {
        self.address
    }

    fn is_connected(&self) -> bool {
        self.card.is_connected()
    }

    fn events(&self) -> Events<'_> {
        [Some(&self.interrupt.0), None, None]
    }

    fn signaled(&mut self, _: usize) -> bool {
        self.card.acknowledge()
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Result<Option<usize>, Error> {
        Ok(self.incoming.take(target))
    }

    fn finish_receiving(&mut self) -> Result<(), Error> {
        self.card.offer(self.incoming.tail());
        Ok(())
    }

    fn has_room(&mut self) -> Result<bool, Error> {
        Ok(self.outgoing.has_room())
    }

    fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        self.tail = self.outgoing.push(packet);
        Ok(())
    }

    fn finish_sending(&mut self) {
        self.card.send(self.tail);
    }
}
