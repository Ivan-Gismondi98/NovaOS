//! Pacchetti di una direzione, affidati al controller in anticipo.

use core::time::Duration;

use nova_driver::Error;
use nova_registers::Registers;
use nova_sound::{Broken, PERIOD_LENGTH};
use nova_sound_port::{Receiver, Sender};
use nova_usb::Endpoint;
use nova_usb_audio::{Assembler, Format, Pace, Packer, Stream};
use nova_xhci::{Outcome, PAGE, Ring, Speed, Work, address_of};

use super::MAX_SOUNDS;
use crate::controller::Controller;
use crate::host::{Shared, allocate};

/// Pagine dei pacchetti, dopo quelle con le code.
const BUFFER_PAGES: usize = 8;
/// Pacchetti preparati insieme, al massimo.
const MAX_PACKETS: usize = 200;
/// Periodi preparati, al massimo e quando si aggiunge silenzio perché il client è in ritardo.
const HIGH: usize = 5;
const LOW: usize = 2;
/// Periodi al secondo.
const PERIODS: u32 = 200;
/// Le due direzioni di ogni dispositivo.
const MAX_ROOMS: usize = 2 * MAX_SOUNDS;
/// Byte di un pacchetto, al massimo.
const MAX_LENGTH: usize = 1024;
/// Un canale che non dà notizie per tutto questo tempo non funziona più.
const TIMEOUT: Duration = Duration::from_secs(1);

/// Nella prima pagina, coda delle risposte del dispositivo e spazio in cui arrivano.
const FEEDBACK_RING: usize = 0;
const FEEDBACK: usize = 1024;
const FEEDBACK_LENGTH: usize = 64;

/// La pagina di una coda ha 255 posti, oltre a quello che rimanda al primo.
const _: () = assert!(MAX_PACKETS < PAGE / 16 - 2);

/// Parti più grandi di una [`Queue`], che restano sempre nello stesso posto: lo stack del driver è piccolo.
pub(super) struct Room {
    /// Di ogni pacchetto: i periodi che vi finiscono, oppure i byte ricevuti.
    notes: &'static mut [u16; MAX_PACKETS],
    packer: &'static mut Packer,
    assembler: &'static mut Assembler,
}

impl Room {
    /// Un posto per ogni direzione di ogni dispositivo.
    pub(super) fn create() -> Result<[Self; MAX_ROOMS], Error> {
        // Il formato vero si imposta con l'uso.
        let format = Format {
            channels: 1,
            width: 2,
        };
        let mut notes = allocate::<_, MAX_ROOMS>()?.iter_mut();
        let mut packers = allocate::<_, MAX_ROOMS>()?.iter_mut();
        let mut assemblers = allocate::<_, MAX_ROOMS>()?.iter_mut();
        let rooms = core::array::from_fn(|_| {
            Some(Self {
                notes: notes.next()?.insert([0; MAX_PACKETS]),
                packer: packers.next()?.insert(Packer::new(format)),
                assembler: assemblers.next()?.insert(Assembler::new(format)),
            })
        });
        let [Some(a), Some(b), Some(c), Some(d)] = rooms else {
            return Err(Error::Unusable("memoria del driver troppo piccola"));
        };
        Ok([a, b, c, d])
    }
}

enum Content {
    Playback {
        pace: Pace,
        /// Campioni del pacchetto in preparazione.
        count: Option<usize>,
        /// Periodi usciti, da comunicare al client.
        finished: u32,
        feedback: Option<Feedback>,
    },
    Capture,
}

/// Risposte del dispositivo, che indicano quanti campioni consuma.
struct Feedback {
    endpoint: Endpoint,
    ring: Ring,
    memory: Registers,
    address: u64,
    /// Lavoro in corso, zero se non se ne aspettano.
    work: u64,
}

pub(super) struct Queue {
    endpoint: Endpoint,
    ring: Ring,
    buffers: Registers,
    address: u64,
    /// Byte riservati a ogni pacchetto, una potenza di 2: così nessuno attraversa un multiplo di 64 KiB.
    size: usize,
    /// Byte di un campione.
    frame: usize,
    /// Pacchetti in un periodo.
    per_period: usize,
    room: Room,
    /// Pacchetti affidati al controller, conclusi, ed esaminati, dall'inizio.
    sent: u64,
    done: u64,
    taken: u64,
    /// Ultima notizia dal controller.
    last: Duration,
    content: Content,
    format: Format,
}

impl Queue {
    /// Pagine occupate: una per le code, poi i pacchetti. Alla coda del suono ne serve una intera.
    pub(super) const PAGES: usize = 2 + BUFFER_PAGES;

    /// Prepara lo spazio, da questa pagina, e prende il posto. `None` se il dispositivo invia o riceve in modi che il driver non prevede.
    pub(super) fn new(
        shared: &Shared,
        start: usize,
        stream: &Stream,
        speed: Speed,
        room: &mut Option<Room>,
    ) -> Result<Option<Self>, Error> {
        let endpoint = stream.endpoint;
        let is_full_speed = speed == Speed::Full;
        let packets = match (speed, endpoint.interval) {
            (Speed::Full, 1) => 1000,
            (Speed::High, interval @ 1..=4) => 8000_u32 >> (interval - 1),
            _ => return Ok(None),
        };
        let frame = stream.format.frame_length();
        let limit = usize::from(endpoint.packet) * (usize::from(endpoint.burst) + 1);
        let pace = Pace::new(packets, is_full_speed);
        // Senza le risposte del dispositivo i pacchetti sono tutti uguali.
        let largest = pace.largest() - usize::from(stream.feedback.is_none());
        let length = if endpoint.is_input {
            limit
        } else {
            largest * frame
        };
        let size = length.next_power_of_two();
        let per_period = (packets / PERIODS) as usize;
        if length > limit.min(MAX_LENGTH) || HIGH * per_period * size > BUFFER_PAGES * PAGE {
            return Ok(None);
        }
        let (page, page_address) = shared.page(start)?;
        let (ring, ring_address) = shared.page(start + 1)?;
        let (buffers, address) = shared.part((start + 2) * PAGE, BUFFER_PAGES * PAGE)?;
        let part = |offset, length| {
            let part = page.part(offset, length);
            part.ok_or(Error::Unusable("memoria del driver troppo piccola"))
        };
        let content = if endpoint.is_input {
            Content::Capture
        } else {
            let feedback = match stream.feedback {
                Some(endpoint) if usize::from(endpoint.packet) <= FEEDBACK_LENGTH => {
                    Some(Feedback {
                        endpoint,
                        ring: Ring::new(part(FEEDBACK_RING, FEEDBACK)?, page_address),
                        memory: part(FEEDBACK, FEEDBACK_LENGTH)?,
                        address: page_address + FEEDBACK as u64,
                        work: 0,
                    })
                }
                Some(_) => return Ok(None),
                None => None,
            };
            Content::Playback {
                pace,
                count: None,
                finished: 0,
                feedback,
            }
        };
        let Some(room) = room.take() else {
            return Ok(None);
        };
        Ok(Some(Self {
            endpoint,
            ring: Ring::new(ring, ring_address),
            buffers,
            address,
            size,
            frame,
            per_period,
            room,
            sent: 0,
            done: 0,
            taken: 0,
            last: Duration::ZERO,
            content,
            format: stream.format,
        }))
    }

    pub(super) fn endpoints(&self) -> impl Iterator<Item = (Endpoint, &Ring)> {
        let feedback = match &self.content {
            Content::Playback { feedback, .. } => feedback.as_ref(),
            Content::Capture => None,
        };
        let feedback = feedback.map(|feedback| (feedback.endpoint, &feedback.ring));
        [Some((self.endpoint, &self.ring)), feedback]
            .into_iter()
            .flatten()
    }

    /// Lascia il posto a un altro dispositivo.
    pub(super) fn into_room(self) -> Room {
        self.room
    }

    /// Istante oltre il quale il canale non funziona più.
    pub(super) fn deadline(&self) -> Option<Duration> {
        (self.sent > self.done).then_some(self.last + TIMEOUT)
    }

    /// Il suono è appena stato acceso. Ciò che era in attesa prima che si spegnesse è già uscito.
    pub(super) fn start(&mut self, controller: &Controller, slot: u8) {
        (self.done, self.taken) = (self.sent, self.sent);
        self.last = nova_rt::now();
        self.clear();
        if let Content::Capture = self.content {
            self.offer(controller, slot);
        }
    }

    /// Il client non c'è più: ciò che resta non riguarda il prossimo.
    pub(super) fn clear(&mut self) {
        match &mut self.content {
            Content::Playback {
                count, finished, ..
            } => {
                *self.room.packer = Packer::new(self.format);
                self.room.notes.fill(0);
                (*count, *finished) = (None, 0);
            }
            Content::Capture => *self.room.assembler = Assembler::new(self.format),
        }
    }

    fn place(number: u64) -> usize {
        (number % MAX_PACKETS as u64) as usize
    }

    /// Posizione di un pacchetto nello spazio: ce ne sono al massimo tanti quanti i pacchetti in attesa.
    fn offset(&self, number: u64) -> usize {
        (number % (HIGH * self.per_period) as u64) as usize * self.size
    }

    /// Affida al controller il prossimo pacchetto.
    fn push(&mut self, length: usize, is_awaited: bool) {
        let address = self.address + self.offset(self.sent) as u64;
        let packet = self.endpoint.packet;
        let work = Work::isochronous(address, length as u32, packet, is_awaited);
        // SAFETY: nessun riferimento Rust indica lo spazio, che si usa di nuovo solo a lavoro concluso. I lavori in
        // corso sono al massimo `MAX_PACKETS`, meno dei posti della coda.
        unsafe { self.ring.push(work) };
        self.sent += 1;
    }

    /// Completa le attese di pacchetti dal microfono.
    fn offer(&mut self, controller: &Controller, slot: u8) {
        let limit = self.taken + (HIGH * self.per_period) as u64;
        if self.sent >= limit {
            return;
        }
        while self.sent < limit {
            self.push(self.packet_length(), true);
        }
        controller.notify(slot, address_of(&self.endpoint));
    }

    /// Byte che il microfono può inviare in un pacchetto.
    fn packet_length(&self) -> usize {
        usize::from(self.endpoint.packet) * (usize::from(self.endpoint.burst) + 1)
    }

    /// È finito un lavoro. Falso se non riguarda questi canali. Dopo un errore il controller può non avvisare di tutti i
    /// pacchetti, ma li esegue in ordine: ciò che precede è finito.
    pub(super) fn complete(
        &mut self,
        endpoint: u8,
        work: u64,
        outcome: Outcome,
        left: u32,
    ) -> bool {
        if let Content::Playback {
            pace,
            feedback: Some(feedback),
            ..
        } = &mut self.content
            && endpoint == address_of(&feedback.endpoint)
        {
            if work == feedback.work {
                feedback.work = 0;
                let mut data = [0; FEEDBACK_LENGTH];
                let length = usize::from(feedback.endpoint.packet).saturating_sub(left as usize);
                feedback.memory.read_bytes(0, &mut data);
                if outcome == Outcome::Done {
                    pace.adjust(&data[..length]);
                }
            }
            return true;
        }
        if endpoint != address_of(&self.endpoint) {
            return false;
        }
        let number = self.ring.age(work);
        let number = number.and_then(|age| self.sent.checked_sub(age as u64));
        let Some(number) = number.filter(|number| *number >= self.done) else {
            // Per esempio l'avviso che la coda è rimasta vuota.
            return true;
        };
        self.last = nova_rt::now();
        let length = self.packet_length();
        for place in self.done..=number {
            let is_last = place == number;
            let note = &mut self.room.notes[Self::place(place)];
            match &mut self.content {
                Content::Playback { finished, .. } => *finished += u32::from(*note),
                Content::Capture if is_last && outcome == Outcome::Done => {
                    *note = length.saturating_sub(left as usize) as u16;
                }
                Content::Capture => *note = 0,
            }
        }
        self.done = number + 1;
        true
    }

    /// Conclude i periodi usciti e prepara i successivi. Se il client è in ritardo prepara silenzio, perché il
    /// dispositivo si aspetta sempre qualcosa.
    pub(super) fn play(
        &mut self,
        port: &mut Receiver,
        controller: &Controller,
        slot: u8,
    ) -> Result<(), Broken> {
        let first = self.sent;
        let mut buffer = [0; MAX_LENGTH];
        let mut data = [0; PERIOD_LENGTH];
        let mut result = Ok(());
        loop {
            let ahead = (self.sent - self.done) as usize;
            let offset = self.offset(self.sent);
            let packer = &mut *self.room.packer;
            let Content::Playback {
                pace,
                count,
                finished,
                ..
            } = &mut self.content
            else {
                break;
            };
            for _ in 0..core::mem::take(finished) {
                port.finish();
            }
            if ahead >= HIGH * self.per_period {
                break;
            }
            let count_now = *count.get_or_insert_with(|| pace.next_packet());
            let length = count_now * self.frame;
            // Un pacchetto lasciato a metà riprende da ciò che era già stato scritto.
            self.buffers.read_bytes(offset, &mut buffer[..length]);
            let ends = packer.fill(&mut buffer[..length], count_now);
            self.buffers.write_bytes(offset, &buffer[..length]);
            if let Some(ends) = ends {
                *count = None;
                self.room.notes[Self::place(self.sent)] = ends.into();
                let is_boundary = (self.sent + 1).is_multiple_of(self.per_period as u64);
                self.push(length, ends > 0 || is_boundary);
                continue;
            }
            match port.take_bytes(&mut data) {
                Ok(true) => packer.add(&data),
                Ok(false) if ahead < LOW * self.per_period => packer.add_silence(),
                Ok(false) => break,
                Err(broken) => {
                    result = Err(broken);
                    break;
                }
            }
        }
        if self.sent > first {
            if first == self.done {
                // Finora non c'era nulla da aspettare.
                self.last = nova_rt::now();
            }
            controller.notify(slot, address_of(&self.endpoint));
            self.listen(controller, slot);
        }
        result
    }

    /// Chiede al dispositivo quanti campioni consuma.
    fn listen(&mut self, controller: &Controller, slot: u8) {
        if let Content::Playback {
            feedback: Some(feedback),
            ..
        } = &mut self.content
            && feedback.work == 0
        {
            let packet = feedback.endpoint.packet;
            let work = Work::isochronous(feedback.address, packet.into(), packet, true);
            // SAFETY: nessun riferimento Rust indica lo spazio, che si legge solo a lavoro concluso. Ce n'è al massimo
            // uno in corso.
            feedback.work = unsafe { feedback.ring.push(work) };
            controller.notify(slot, address_of(&feedback.endpoint));
        }
    }

    /// Consegna i periodi registrati.
    pub(super) fn record(
        &mut self,
        port: &mut Sender,
        controller: &Controller,
        slot: u8,
    ) -> Result<(), Broken> {
        let mut buffer = [0; MAX_LENGTH];
        while self.taken < self.done {
            let length = usize::from(self.room.notes[Self::place(self.taken)]).min(MAX_LENGTH);
            let packet = &mut buffer[..length];
            self.buffers.read_bytes(self.offset(self.taken), packet);
            self.taken += 1;
            // Senza posto nella porta il periodo va perso.
            let assembler = &mut *self.room.assembler;
            assembler.add(packet, |period| port.send_bytes(period).map(drop))?;
        }
        self.offer(controller, slot);
        Ok(())
    }
}
