//! Tastiere e mouse collegati, e i dati che inviano.

use nova_driver::Error;
use nova_hid::{Device as Reader, MAX_REPORT, Output};
use nova_input_server::Server;
use nova_registers::Registers;
use nova_usb::{Configuration, Endpoint, HID_CLASS, Transfer};
use nova_xhci::{PAGE, Ring, Work, address_of};

use crate::controller::Controller;
use crate::host::{Shared, allocate};

/// Interfacce usate insieme, al massimo. Una tastiera ne può avere più di una.
pub(crate) const MAX_INPUTS: usize = 16;

/// Ogni interfaccia ha una pagina: la coda, poi lo spazio per i rapporti in arrivo.
const RING: usize = 1024;
const BUFFERS: usize = 4;
const BUFFER: usize = (PAGE - RING) / BUFFERS;
const _: () = assert!(BUFFER >= MAX_REPORT);

/// Interfaccia di un dispositivo.
pub(crate) struct Input {
    /// Numero del dispositivo.
    slot: u8,
    pub(crate) number: u8,
    /// Byte della descrizione dei rapporti.
    pub(crate) description: u16,
    pub(crate) endpoint: Endpoint,
    pub(crate) ring: Ring,
    memory: Registers,
    /// Indirizzo di `memory` per il controller.
    address: u64,
    /// Lavoro in corso per ogni spazio.
    works: [u64; BUFFERS],
    /// Byte chiesti ogni volta.
    length: u16,
    /// Assente finché la descrizione non è stata letta.
    reader: Option<Reader>,
}

impl Input {
    /// Affida uno spazio al controller, per un altro rapporto.
    fn offer(&mut self, index: usize) {
        let address = self.address + (index * BUFFER) as u64;
        // SAFETY: nessun riferimento Rust indica lo spazio, che si legge solo a trasferimento concluso. I lavori in
        // corso sono al massimo `BUFFERS`, molti meno dei posti della coda.
        self.works[index] = unsafe { self.ring.push(Work::transfer(address, self.length.into())) };
    }

    /// Tastiera, mouse o entrambi.
    pub(crate) fn name(&self) -> &'static str {
        let Some(reader) = &self.reader else {
            return "interfaccia non utilizzabile";
        };
        match (
            reader.has_keys(),
            reader.has_motion(),
            reader.has_position(),
        ) {
            (true, false, false) => "tastiera",
            (true, _, _) => "tastiera e mouse",
            (false, _, true) => "tavoletta",
            _ => "mouse",
        }
    }
}

pub(crate) struct Inputs {
    shared: Shared,
    /// Posizione della prima pagina in `shared`.
    start: usize,
    list: &'static mut [Option<Input>; MAX_INPUTS],
}

impl Inputs {
    pub(crate) fn new(shared: Shared, start: usize) -> Result<Self, Error> {
        Ok(Self {
            shared,
            start,
            list: allocate()?,
        })
    }

    /// Riserva un posto a ogni interfaccia che può essere una tastiera o un mouse. Restituisce quante sono.
    pub(crate) fn add(
        &mut self,
        slot: u8,
        configuration: &Configuration<'_>,
    ) -> Result<usize, Error> {
        let mut count = 0;
        for interface in configuration.interfaces() {
            let mut endpoints = interface.endpoints.into_iter().flatten();
            let endpoint = endpoints
                .find(|endpoint| endpoint.is_input && endpoint.transfer == Transfer::Interrupt);
            let ([HID_CLASS, ..], Some(description), Some(endpoint)) =
                (interface.class, interface.report_length, endpoint)
            else {
                continue;
            };
            // Due canali uguali confonderebbero i dati.
            let is_same = |other: &Input| other.endpoint.number == endpoint.number;
            if self.of(slot).any(is_same) {
                continue;
            }
            let Some(index) = self.list.iter().position(Option::is_none) else {
                break;
            };
            let start = self.start + index * PAGE;
            let (ring, ring_address) = self.shared.part(start, RING)?;
            let (memory, address) = self.shared.part(start + RING, PAGE - RING)?;
            self.list[index] = Some(Input {
                slot,
                number: interface.number,
                description,
                endpoint,
                ring: Ring::new(ring, ring_address),
                memory,
                address,
                works: [0; BUFFERS],
                length: 0,
                reader: None,
            });
            count += 1;
        }
        Ok(count)
    }

    /// Interfacce di un dispositivo.
    pub(crate) fn of(&self, slot: u8) -> impl Iterator<Item = &Input> {
        let inputs = self.list.iter().flatten();
        inputs.filter(move |input| input.slot == slot)
    }

    fn of_mut(&mut self, slot: u8) -> impl Iterator<Item = &mut Input> {
        let inputs = self.list.iter_mut().flatten();
        inputs.filter(move |input| input.slot == slot)
    }

    /// Assegna la descrizione dei rapporti a una delle interfacce di [`Self::of`].
    pub(crate) fn describe(
        &mut self,
        slot: u8,
        index: usize,
        description: &[u8],
    ) -> Result<(), nova_hid::Error> {
        let reader = Reader::new(description)?;
        if let Some(input) = self.of_mut(slot).nth(index) {
            // Il dispositivo può riempire l'ultimo pacchetto: uno spazio più corto sarebbe un errore.
            let length = reader
                .report_length()
                .next_multiple_of(input.endpoint.packet);
            input.length = length.min(BUFFER as u16);
            input.reader = Some(reader);
        }
        Ok(())
    }

    /// Comincia a leggere i dati. Falso se nessuna interfaccia è utilizzabile.
    pub(crate) fn start(&mut self, controller: &Controller, slot: u8) -> bool {
        let mut is_used = false;
        for input in self.of_mut(slot).filter(|input| input.reader.is_some()) {
            for index in 0..BUFFERS {
                input.offer(index);
            }
            controller.notify(slot, address_of(&input.endpoint));
            is_used = true;
        }
        is_used
    }

    /// Un dispositivo ha inviato dati a un canale; `left` sono i byte rimasti liberi.
    pub(crate) fn receive(
        &mut self,
        controller: &Controller,
        server: &mut Server,
        (slot, endpoint): (u8, u8),
        work: u64,
        left: u32,
    ) -> Result<(), Error> {
        let mut inputs = self.of_mut(slot);
        let Some(input) = inputs.find(|input| address_of(&input.endpoint) == endpoint) else {
            return Ok(());
        };
        let Some(index) = input.works.iter().position(|known| *known == work) else {
            return Ok(());
        };
        let mut report = [0; BUFFER];
        let length = usize::from(input.length).saturating_sub(left as usize);
        let report = &mut report[..length];
        input.memory.read_bytes(index * BUFFER, report);
        input.offer(index);
        controller.notify(slot, endpoint);
        if let Some(reader) = &mut input.reader {
            deliver(server, reader.add(report))?;
        }
        Ok(())
    }

    /// Il dispositivo non c'è più.
    pub(crate) fn remove(&mut self, slot: u8, server: &mut Server) -> Result<(), Error> {
        for place in self.list.iter_mut() {
            if let Some(mut input) = place.take_if(|input| input.slot == slot)
                && let Some(reader) = &mut input.reader
            {
                deliver(server, reader.release())?;
            }
        }
        Ok(())
    }

    /// Chi riceve gli eventi è cambiato o ne ha persi.
    pub(crate) fn reset(&mut self) {
        let readers = self.list.iter_mut().flatten();
        for reader in readers.filter_map(|input| input.reader.as_mut()) {
            reader.reset();
        }
    }
}

fn deliver(server: &mut Server, output: Output<'_>) -> Result<(), Error> {
    match output {
        Output::Nothing => Ok(()),
        Output::Lost => server.lose(nova_rt::now()),
        Output::Events(kinds) => server.push(nova_rt::now(), kinds),
    }
}
