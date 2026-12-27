//! Scheda di rete VirtIO, simulata da QEMU.

mod buffers;

use nova_driver::Error;
use nova_driver::virtio::transport;
use nova_ethernet::MAX_PACKET;
use nova_rt::device::Control;
use nova_rt::ipc::Event;
use nova_virtio::Registers;

use self::buffers::Buffers;
use crate::card::{Card, Events};

/// Funzioni VirtIO.
const HAS_ADDRESS: u64 = 1 << 5;
const HAS_STATUS: u64 = 1 << 16;

/// Registri propri della scheda.
const STATUS: usize = 6;
const CONNECTED: u16 = 1;
/// Interrupt per le modifiche ai registri, dopo quelli delle due code.
const CHANGES: u16 = 2;

pub(crate) struct VirtioCard {
    incoming: Buffers,
    outgoing: Buffers,
    registers: Registers,
    has_status: bool,
    /// Segnalato quando cambiano i registri della scheda, e quindi il cavo.
    changes: Event,
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

impl VirtioCard {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        let accepted = transport.start(HAS_ADDRESS | HAS_STATUS)?;
        if accepted & HAS_ADDRESS == 0 {
            return Err(nova_virtio::Error::Features.into());
        }
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= STATUS + 2)
            .ok_or(nova_virtio::Error::Layout)?;
        let mut incoming = Buffers::new(&control, &transport, 0)?;
        let outgoing = Buffers::new(&control, &transport, 1)?;
        let changes = control.connect_interrupt(CHANGES)?;
        transport.connect_changes(CHANGES)?;
        incoming.offer()?;
        transport.finish();
        incoming.notify();
        Ok(Self {
            incoming,
            outgoing,
            registers,
            has_status: accepted & HAS_STATUS != 0,
            changes,
            _control: control,
        })
    }
}

impl Card for VirtioCard {
    fn address(&self) -> [u8; 6] {
        core::array::from_fn(|index| self.registers.read(index))
    }

    /// Senza [`HAS_STATUS`] il cavo si considera collegato, come prevede VirtIO.
    fn is_connected(&self) -> bool {
        !self.has_status || self.registers.read::<u16>(STATUS) & CONNECTED != 0
    }

    fn events(&self) -> Events<'_> {
        [
            Some(&self.changes.0),
            Some(self.incoming.interrupt()),
            Some(self.outgoing.interrupt()),
        ]
    }

    fn signaled(&mut self, event: usize) -> bool {
        event == 0
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Result<Option<usize>, Error> {
        self.incoming.take(Some(target))
    }

    fn finish_receiving(&mut self) -> Result<(), Error> {
        self.incoming.offer()?;
        self.incoming.notify();
        Ok(())
    }

    fn has_room(&mut self) -> Result<bool, Error> {
        while self.outgoing.take(None)?.is_some() {}
        Ok(self.outgoing.has_room())
    }

    fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        self.outgoing.send(packet)
    }

    fn finish_sending(&mut self) {
        self.outgoing.notify();
    }
}
