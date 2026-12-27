//! Interfaccia ALSA: `/dev/snd/pcmC0D0p` e `pcmC0D0c` per suonare e registrare, `controlC0` per descrivere la scheda.
//!
//! Il programma può scrivere i campioni in una memoria che su Linux condivide con la scheda: qui è solo sua, e si
//! trasferiscono quando comunica la propria posizione con [`SYNCHRONIZE`]. Una sua pausa non è un errore: finché non arriva
//! altro suono c'è silenzio.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::time::Duration;

use nova_audio_client::Audio;
use nova_linux_abi::{Errno, choose_parameters, refine_parameters};

use super::{State, convert};
use crate::files::{BROKEN, INPUT, OUTPUT, flags};
use crate::sockets::Waited;

/// Richieste di `ioctl` per suonare o registrare.
mod request {
    pub(super) const VERSION: u64 = 0x8004_4100;
    pub(super) const INFO: u64 = 0x8120_4101;
    pub(super) const TIMES: u64 = 0x4004_4102;
    pub(super) const CLOCK: u64 = 0x4004_4103;
    pub(super) const PROGRAM_VERSION: u64 = 0x4004_4104;
    pub(super) const REFINE: u64 = 0xc260_4110;
    pub(super) const PARAMETERS: u64 = 0xc260_4111;
    pub(super) const RELEASE: u64 = 0x4112;
    pub(super) const BEHAVIOR: u64 = 0xc088_4113;
    pub(super) const STATUS: u64 = 0x8098_4120;
    pub(super) const DELAY: u64 = 0x8008_4121;
    pub(super) const UPDATE: u64 = 0x4122;
    pub(super) const CHANNEL: u64 = 0x8018_4132;
    pub(super) const PREPARE: u64 = 0x4140;
    pub(super) const RESET: u64 = 0x4141;
    pub(super) const START: u64 = 0x4142;
    pub(super) const DROP: u64 = 0x4143;
    pub(super) const DRAIN: u64 = 0x4144;
}

/// Richieste alla scheda.
mod card {
    pub(super) const VERSION: u64 = 0x8004_5500;
    pub(super) const INFO: u64 = 0x8178_5501;
    pub(super) const CONTROLS: u64 = 0xc050_5510;
    pub(super) const EVENTS: u64 = 0xc004_5516;
    pub(super) const NEXT_OTHER: u64 = 0x8004_5520;
    pub(super) const NEXT: u64 = 0x8004_5530;
    pub(super) const SOUND_INFO: u64 = 0xc120_5531;
    pub(super) const PREFERENCE: u64 = 0x4004_5532;
    pub(super) const NEXT_MUSIC: u64 = 0x8004_5540;
    pub(super) const POWER: u64 = 0x8004_55d1;
}

/// Trasferimenti: l'argomento contiene il risultato, l'indirizzo dei campioni e il loro numero.
pub(crate) const WRITE_FRAMES: u64 = 0x4018_4150;
pub(crate) const READ_FRAMES: u64 = 0x8018_4151;

/// Scambia le posizioni del programma e del dispositivo.
pub(crate) const SYNCHRONIZE: u64 = 0xc088_4123;

const PLAYBACK: &[u8] = b"/dev/snd/pcmC0D0p";
const CAPTURE: &[u8] = b"/dev/snd/pcmC0D0c";
const CARD: &[u8] = b"/dev/snd/controlC0";

/// Posizione del programma nell'argomento di [`SYNCHRONIZE`].
const CONTROL: usize = 72;

const NAME: &[u8] = b"NOVA OS";

/// File dell'interfaccia.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Device {
    Playback,
    Capture,
    Card,
}

impl Device {
    pub(crate) fn from_path(path: &[u8]) -> Option<Self> {
        match path {
            PLAYBACK => Some(Self::Playback),
            CAPTURE => Some(Self::Capture),
            CARD => Some(Self::Card),
            _ => None,
        }
    }
}

/// Stati di ALSA.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Phase {
    Open = 0,
    /// Formato scelto.
    Ready = 1,
    /// Il suono si può scrivere, ma non esce ancora.
    Prepared = 2,
    Running = 3,
}

pub(crate) struct Pcm(RefCell<Stream>);

struct Stream {
    sound: State,
    records: bool,
    phase: Phase,
    /// Campioni che possono attendere.
    size: u64,
    /// Indirizzo della memoria con i campioni, se il programma l'ha chiesta.
    memory: Option<u64>,
    /// Campioni registrati che il programma ha già usato in quella memoria.
    used: u64,
    /// Campioni liberi, o registrati, che bastano a svegliare chi attende.
    least: u64,
    /// Campioni in attesa con cui il suono parte da solo.
    start: u64,
    /// Orologio degli istanti: la data, o il tempo dall'avvio.
    uses_date: bool,
    started: Duration,
}

impl Pcm {
    /// `access` sono le opzioni di apertura.
    pub(crate) fn open(audio: Rc<Audio>, access: u64, records: bool) -> Result<Self, Errno> {
        let wrong = if records {
            flags::WRITE_ONLY
        } else {
            flags::READ_ONLY
        };
        if access == wrong {
            return Err(Errno::Invalid);
        }
        let mut sound = State::new(audio);
        sound.can_record = records;
        if records {
            // Senza il permesso l'errore arriva subito. Il microfono resta spento fino alla partenza.
            sound.input()?;
            sound.input = None;
        } else {
            sound.output = Some(sound.audio.play().map_err(convert)?);
        }
        Ok(Self(RefCell::new(Stream {
            sound,
            records,
            phase: Phase::Open,
            size: 0,
            memory: None,
            used: 0,
            least: 1,
            start: 1,
            uses_date: true,
            started: Duration::ZERO,
        })))
    }

    /// Byte di un campione per tutti i canali.
    pub(crate) fn frame_size(&self) -> u64 {
        self.0.borrow().sound.format.frame_size() as u64
    }

    pub(crate) fn write(&self, source: &[u8]) -> Result<usize, Errno> {
        let stream = &mut *self.0.borrow_mut();
        let length = stream.write(source)?;
        if stream.phase == Phase::Prepared && stream.size - stream.available()? >= stream.start {
            stream.start()?;
        }
        stream.advance();
        Ok(length)
    }

    pub(crate) fn read(&self, target: &mut [u8]) -> Result<usize, Errno> {
        let stream = &mut *self.0.borrow_mut();
        if !stream.records {
            return Err(Errno::BadFile);
        }
        stream.check_prepared()?;
        if stream.phase == Phase::Prepared {
            stream.start()?;
        }
        let size = stream.sound.format.frame_size();
        let length = target.len() / size * size;
        stream.sound.read(&mut target[..length])
    }

    /// Il programma ha chiesto la memoria per i campioni. Restituisce quanti byte deve avere, almeno.
    pub(crate) fn memory_length(&self) -> Result<u64, Errno> {
        let stream = self.0.borrow();
        stream.check_ready()?;
        Ok(stream.size * stream.sound.format.frame_size() as u64)
    }

    pub(crate) fn set_memory(&self, address: u64) {
        self.0.borrow_mut().memory = Some(address);
    }

    /// Prossima parte della memoria da trasferire, prima di [`SYNCHRONIZE`] con argomento `data`: indirizzo e lunghezza.
    /// Il programma l'ha appena riempita, oppure va riempita con i campioni registrati.
    pub(crate) fn next_part(&self, data: &[u8]) -> Result<Option<(u64, u64)>, Errno> {
        const KEEPS_POSITION: u64 = 2;
        let stream = &mut *self.0.borrow_mut();
        let Some(memory) = stream.memory else {
            return Ok(None);
        };
        let size = stream.sound.format.frame_size() as u64;
        let position = (word(data, 0) & KEEPS_POSITION == 0).then(|| word(data, CONTROL));
        let (first, count) = if stream.records {
            let received = stream.sound.captured.total / size;
            if let Some(position) = position {
                stream.used = position.clamp(stream.used, received);
            }
            if stream.phase != Phase::Running {
                return Ok(None);
            }
            let waiting = stream.sound.recorded()? as u64 / size;
            (
                received,
                waiting.min(stream.used + stream.size - 1 - received),
            )
        } else {
            let [written, _] = stream.positions()?;
            let new = position.unwrap_or(written).saturating_sub(written);
            if new > 0 && new > stream.available()? {
                return Err(Errno::Invalid);
            }
            (written, new)
        };
        // Alla fine la memoria ricomincia.
        let start = first % stream.size;
        let count = count.min(stream.size - start);
        Ok((count > 0).then_some((memory + start * size, count * size)))
    }

    /// Trasferisce una parte indicata da [`Self::next_part`]. Falso se per ora non c'è altro.
    pub(crate) fn take_part(&self, part: &[u8]) -> Result<bool, Errno> {
        self.0.borrow_mut().write(part).map(|count| count > 0)
    }

    /// Come [`Self::take_part`], per chi registra.
    pub(crate) fn fill_part(&self, part: &mut [u8]) -> Result<bool, Errno> {
        match self.0.borrow_mut().sound.read(part) {
            Ok(count) => Ok(count > 0),
            Err(Errno::TryAgain) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn records(&self) -> bool {
        self.0.borrow().records
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self) -> u16 {
        let stream = &mut *self.0.borrow_mut();
        let event = if stream.records { INPUT } else { OUTPUT };
        if stream.check_prepared().is_err() {
            return event | BROKEN;
        }
        stream.advance();
        match stream.available() {
            Ok(available) if available >= stream.least => event,
            Ok(_) => 0,
            Err(_) => event | BROKEN,
        }
    }

    /// Esegue una richiesta. `data` è l'argomento, che può cambiare.
    pub(crate) fn control(&self, command: u64, data: &mut [u8]) -> Result<(), Errno> {
        /// Versione 2.0.12: le successive aggiungono richieste facoltative.
        const VERSION: u32 = 0x2_000c;
        const DATE: u32 = 0;
        /// Numeri del dispositivo dichiarati da [`request::BEHAVIOR`], tutti di 8 byte.
        const LEAST: usize = 16;
        const START: usize = 32;
        const BOUNDARY: usize = 64;
        let stream = &mut *self.0.borrow_mut();
        match command {
            request::VERSION => put(data, 0, &VERSION.to_le_bytes()),
            request::INFO => describe(data, stream.records),
            request::CLOCK => stream.uses_date = word(data, 0) as u32 == DATE,
            // Gli istanti ci sono sempre, e ogni aggiornamento usa già la posizione vera.
            request::TIMES | request::PROGRAM_VERSION | request::UPDATE | request::RESET => {}
            request::REFINE => {
                let data = data.first_chunk_mut().ok_or(Errno::Invalid)?;
                refine_parameters(data).ok_or(Errno::Invalid)?;
            }
            request::PARAMETERS => {
                if matches!(stream.phase, Phase::Running) {
                    return Err(Errno::BadState);
                }
                let data = data.first_chunk_mut().ok_or(Errno::Invalid)?;
                let plan = choose_parameters(data).ok_or(Errno::Invalid)?;
                stream.sound.set_format(plan.format);
                stream.size = plan.size.into();
                (stream.least, stream.start) = (1, 1);
                stream.memory = None;
                stream.stop()?;
            }
            request::RELEASE => {
                stream.stop()?;
                stream.memory = None;
                stream.phase = Phase::Open;
            }
            request::BEHAVIOR => {
                stream.check_ready()?;
                if word(data, 0) as u32 > 1 {
                    return Err(Errno::Invalid);
                }
                stream.least = word(data, LEAST).clamp(1, stream.size);
                stream.start = word(data, START).max(1);
                // Le posizioni contano fino a un multiplo dello spazio, che non si raggiunge mai.
                let boundary = stream.size << (stream.size.leading_zeros() - 2);
                put(data, BOUNDARY, &boundary.to_le_bytes());
            }
            request::STATUS => {
                stream.check_ready()?;
                stream.write_status(data)?;
            }
            request::DELAY => {
                stream.check_prepared()?;
                put(data, 0, &stream.delay()?.to_le_bytes());
            }
            // La libreria di ALSA la usa già prima di scegliere il formato.
            SYNCHRONIZE => stream.synchronize(data)?,
            request::CHANNEL => {
                stream.check_ready()?;
                let format = stream.sound.format;
                let step = format.frame_size() as u32 * 8;
                let channels = format.channels() as u32;
                let channel = word(data, 0) as u32;
                if channel >= channels {
                    return Err(Errno::Invalid);
                }
                // Inizio della memoria, poi primo bit del canale e distanza tra due campioni.
                put(data, 8, &0_u64.to_le_bytes());
                put(data, 16, &(channel * (step / channels)).to_le_bytes());
                put(data, 20, &step.to_le_bytes());
            }
            request::PREPARE => {
                stream.check_ready()?;
                if stream.phase == Phase::Running {
                    return Err(Errno::Busy);
                }
                stream.stop()?;
                stream.phase = Phase::Prepared;
            }
            request::START => {
                if stream.phase != Phase::Prepared {
                    return Err(Errno::BadState);
                }
                stream.start()?;
            }
            request::DROP => {
                stream.check_ready()?;
                stream.stop()?;
            }
            request::DRAIN => {
                stream.check_ready()?;
                if !stream.records {
                    stream.sound.finish()?;
                }
                stream.stop()?;
            }
            _ => return Err(Errno::NotTerminal),
        }
        Ok(())
    }

    /// Attende che il suono sia uscito.
    pub(crate) fn finish(&self) {
        let stream = &mut *self.0.borrow_mut();
        // Come su Linux, ciò che non è mai partito si scarta.
        if stream.phase == Phase::Running && !stream.records {
            let _ = stream.sound.finish();
        }
    }

    /// Aggiunge gli oggetti da attendere.
    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        self.0.borrow().sound.waited(list);
    }
}

impl Stream {
    fn check_ready(&self) -> Result<(), Errno> {
        if self.phase == Phase::Open {
            return Err(Errno::BadState);
        }
        Ok(())
    }

    fn check_prepared(&self) -> Result<(), Errno> {
        if matches!(self.phase, Phase::Open | Phase::Ready) {
            return Err(Errno::BadState);
        }
        Ok(())
    }

    /// Converte ciò che trova posto, senza farlo partire.
    fn write(&mut self, source: &[u8]) -> Result<usize, Errno> {
        if self.records {
            return Err(Errno::BadFile);
        }
        self.check_prepared()?;
        let size = self.sound.format.frame_size();
        let free = self.available()? as usize * size;
        let length = source.len().min(free) / size * size;
        if length == 0 && source.len() >= size {
            return Err(Errno::TryAgain);
        }
        let sound = &mut self.sound;
        sound.reader.read(&source[..length], &mut sound.frames);
        sound.played.total += length as u64;
        Ok(length)
    }

    fn start(&mut self) -> Result<(), Errno> {
        if self.records {
            self.sound.input()?;
        }
        self.phase = Phase::Running;
        self.started = self.now();
        self.advance();
        Ok(())
    }

    /// Scarta il suono e spegne il microfono.
    fn stop(&mut self) -> Result<(), Errno> {
        let sound = &mut self.sound;
        if self.phase == Phase::Running && !self.records {
            // Una porta nuova: il suono in attesa nella precedente non esce.
            sound.output = None;
            sound.output = Some(sound.audio.play().map_err(convert)?);
        }
        sound.input = None;
        self.used = 0;
        sound.set_format(sound.format);
        sound.frames.clear();
        self.phase = Phase::Ready;
        Ok(())
    }

    /// Consegna il suono che prima non trovava posto.
    fn advance(&mut self) {
        if self.phase == Phase::Running && !self.records {
            // Un errore ricompare con la prossima richiesta.
            let _ = self.sound.send();
        }
    }

    /// Campioni trasferiti con il programma e con il servizio.
    fn positions(&mut self) -> Result<[u64; 2], Errno> {
        let sound = &mut self.sound;
        let size = sound.format.frame_size() as u64;
        let is_running = self.phase == Phase::Running;
        if self.records {
            let received = sound.captured.total / size;
            let read = if self.memory.is_some() {
                self.used
            } else {
                received
            };
            let waiting = if is_running {
                sound.recorded()? as u64 / size
            } else {
                0
            };
            return Ok([read, (received + waiting).min(read + self.size)]);
        }
        let written = sound.played.total / size;
        if is_running {
            let played = written.saturating_sub(sound.delay()? as u64 / size);
            // La conversione arrotonda: la posizione non torna mai indietro.
            sound.played.position = sound.played.position.max(played);
        }
        Ok([written, sound.played.position])
    }

    /// Campioni che si possono scrivere o leggere.
    fn available(&mut self) -> Result<u64, Errno> {
        let [program, service] = self.positions()?;
        Ok(if self.records {
            service - program
        } else {
            (service + self.size).saturating_sub(program)
        })
    }

    /// Campioni tra il programma e l'altoparlante, o il microfono.
    fn delay(&mut self) -> Result<u64, Errno> {
        let [program, service] = self.positions()?;
        Ok(program.abs_diff(service))
    }

    fn now(&self) -> Duration {
        let date = self.uses_date.then(nova_rt::date).flatten();
        date.unwrap_or_else(nova_rt::now)
    }

    /// `struct snd_pcm_status`.
    fn write_status(&mut self, data: &mut [u8]) -> Result<(), Errno> {
        let [program, service] = self.positions()?;
        let available = self.available()?;
        data.fill(0);
        put(data, 0, &(self.phase as u32).to_le_bytes());
        put_time(data, 8, self.started);
        put_time(data, 24, self.now());
        let delay = program.abs_diff(service);
        for (index, value) in [program, service, delay, available, available]
            .into_iter()
            .enumerate()
        {
            put(data, 40 + index * 8, &value.to_le_bytes());
        }
        Ok(())
    }

    /// `struct snd_pcm_sync_ptr`: sostituisce le due pagine che Linux condivide con il programma.
    fn synchronize(&mut self, data: &mut [u8]) -> Result<(), Errno> {
        const KEEPS_LEAST: u64 = 4;
        const STATUS: usize = 8;
        if word(data, 0) & KEEPS_LEAST == 0 {
            self.least = word(data, CONTROL + 8).clamp(1, self.size.max(1));
        }
        self.advance();
        let [program, mut service] = self.positions()?;
        if self.records && self.memory.is_some() {
            // Solo ciò che è già nella memoria.
            service = self.sound.captured.total / self.sound.format.frame_size() as u64;
        }
        if self.phase == Phase::Running {
            // Con tutto lo spazio libero, o tutto pieno, la libreria di ALSA ferma il programma con un errore.
            service = if self.records {
                service.min(program + self.size - 1)
            } else {
                service.min(program.saturating_sub(1))
            };
        }
        data[STATUS..].fill(0);
        put(data, STATUS, &(self.phase as u32).to_le_bytes());
        put(data, STATUS + 8, &service.to_le_bytes());
        put_time(data, STATUS + 16, self.now());
        put(data, CONTROL, &program.to_le_bytes());
        put(data, CONTROL + 8, &self.least.to_le_bytes());
        Ok(())
    }
}

/// Risponde alle richieste sulla scheda. Non ha regolazioni: i volumi spettano al servizio audio.
pub(crate) fn control_card(command: u64, data: &mut [u8]) -> Result<(), Errno> {
    /// Versione 2.0.7.
    const VERSION: u32 = 0x2_0007;
    const NONE: u32 = u32::MAX;
    match command {
        card::VERSION => put(data, 0, &VERSION.to_le_bytes()),
        card::INFO => {
            data.fill(0);
            // Identificatore, driver, nome breve, nome completo e nome delle regolazioni.
            for start in [8, 24, 40, 72, 168] {
                let is_identifier = start < 40;
                put(data, start, if is_identifier { b"NOVA" } else { NAME });
            }
        }
        // Quante regolazioni ci sono e quante ne sono state descritte.
        card::CONTROLS => data[8..16].fill(0),
        card::EVENTS | card::POWER => data.fill(0),
        card::NEXT_OTHER | card::NEXT_MUSIC => put(data, 0, &NONE.to_le_bytes()),
        card::NEXT => {
            let next = if word(data, 0) as u32 == NONE {
                0
            } else {
                NONE
            };
            put(data, 0, &next.to_le_bytes());
        }
        card::SOUND_INFO => {
            let (device, stream) = (word(data, 0) as u32, word(data, 8) as u32);
            if device != 0 || stream > 1 {
                return Err(Errno::NoTerminal);
            }
            describe(data, stream == 1);
        }
        card::PREFERENCE => {}
        _ => return Err(Errno::NotTerminal),
    }
    Ok(())
}

/// `struct snd_pcm_info` dell'unico dispositivo.
fn describe(data: &mut [u8], records: bool) {
    data.fill(0);
    put(data, 8, &u32::from(records).to_le_bytes());
    for start in [16, 80, 160] {
        put(data, start, NAME);
    }
    // Un solo flusso, sempre libero: il servizio audio unisce quelli di più programmi.
    for start in [200, 204] {
        put(data, start, &1_u32.to_le_bytes());
    }
}

fn put(data: &mut [u8], start: usize, value: &[u8]) {
    data[start..start + value.len()].copy_from_slice(value);
}

fn put_time(data: &mut [u8], start: usize, time: Duration) {
    put(data, start, &time.as_secs().to_le_bytes());
    let nanoseconds = u64::from(time.subsec_nanos());
    put(data, start + 8, &nanoseconds.to_le_bytes());
}

/// Numero di 8 byte, o di meno se `data` finisce prima.
fn word(data: &[u8], start: usize) -> u64 {
    let mut value = [0; 8];
    for (value, byte) in value.iter_mut().zip(&data[start..]) {
        *value = *byte;
    }
    u64::from_le_bytes(value)
}
