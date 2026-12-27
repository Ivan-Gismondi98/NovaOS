//! Schede audio Intel HDA: avvio, attese e passaggio dei periodi. Registri, codec e memoria sono in `nova-hda`.

use core::time::Duration;

use nova_driver::Error;
use nova_hda::{
    Ask, Capture, Codec, Commands, Controller, Outputs, Playback, REGION, STREAM_LENGTH, Stream,
    Verb,
};
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_rt::ipc::Event;
use nova_sound::{Direction, PERIOD_LENGTH};
use nova_sound_port::{Receiver, Sender};
use nova_sound_server::{Card, Moved};

use crate::card::{Device, Events};

const POLL: Duration = Duration::from_millis(1);
/// Tempo concesso alla scheda per ciò che di solito è immediato.
const TIMEOUT: Duration = Duration::from_millis(100);
/// Tempo concesso ai codec per presentarsi dopo un ripristino.
const CODEC_DELAY: Duration = Duration::from_millis(2);

/// Numeri che collegano i flussi ai convertitori.
const OUTPUT_TAG: u8 = 1;
const INPUT_TAG: u8 = 2;

pub(crate) struct HdaCard {
    controller: Controller,
    link: Link,
    output: Option<Side<Playback>>,
    /// Codec che riproduce, e sue uscite.
    codec: Option<(u8, Outputs)>,
    input: Option<Side<Capture>>,
    /// Periodi suonati, da comunicare al client.
    finished: u64,
    data: [u8; PERIOD_LENGTH],
    interrupt: Event,
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

/// Una direzione della scheda.
struct Side<T> {
    stream: Stream,
    /// Indirizzo della memoria per la scheda.
    memory: u64,
    sound: T,
}

/// Dialogo con i codec.
struct Link {
    commands: Commands,
    /// Codec che hanno inviato un avviso non ancora considerato, un bit ciascuno.
    notices: u16,
}

/// Dialogo con un solo codec.
struct Line<'a> {
    link: &'a mut Link,
    codec: u8,
}

impl Link {
    fn to(&mut self, codec: u8) -> Line<'_> {
        Line { link: self, codec }
    }

    /// Prossima risposta a un comando, se è arrivata. Gli avvisi si ricordano soltanto.
    fn receive(&mut self) -> Option<nova_hda::Response> {
        while let Some(response) = self.commands.receive() {
            if !response.is_notice {
                return Some(response);
            }
            self.notices |= 1 << response.codec;
        }
        None
    }
}

impl Ask for Line<'_> {
    type Error = Error;

    fn ask(&mut self, verb: Verb) -> Result<u32, Error> {
        self.link.commands.send(self.codec, verb);
        let end = nova_rt::now() + TIMEOUT;
        loop {
            match self.link.receive() {
                Some(response) if response.codec == self.codec => return Ok(response.value),
                Some(_) => {}
                None if nova_rt::now() >= end => return Err(Error::TimedOut),
                // Una risposta richiede 40 microsecondi: non conviene cedere il processore.
                None => core::hint::spin_loop(),
            }
        }
    }
}

fn wait_until(mut condition: impl FnMut() -> bool) -> Result<(), Error> {
    let end = nova_rt::now() + TIMEOUT;
    while !condition() {
        if nova_rt::now() >= end {
            return Err(Error::TimedOut);
        }
        nova_rt::sleep(POLL)?;
    }
    Ok(())
}

/// Memoria condivisa con la scheda, e suo indirizzo per essa.
fn share(
    control: &Control,
    controller: &Controller,
    length: usize,
) -> Result<(Registers, u64), Error> {
    let memory = control.map_memory(length)?;
    if !controller.reaches(memory.address + memory.length as u64 - 1) {
        return Err(Error::Unusable("memoria fuori dalla portata della scheda"));
    }
    // SAFETY: la memoria resta accessibile fino alla fine del programma e la usa solo chi riceve il valore.
    let shared = unsafe { Registers::new(memory.start, memory.length) };
    Ok((shared, memory.address))
}

fn reset(stream: &Stream) -> Result<(), Error> {
    stream.reset();
    wait_until(|| stream.is_reset())?;
    stream.leave_reset();
    wait_until(|| !stream.is_reset())
}

/// Prepara un codec per riprodurre e per registrare, se ne è capace e se gli viene chiesto. Restituisce le uscite accese e
/// se può registrare.
fn prepare(
    line: &mut Line<'_>,
    can_play: bool,
    can_record: bool,
) -> Result<(Option<Outputs>, bool), Error> {
    let Some(codec) = Codec::read(line)? else {
        return Ok((None, false));
    };
    let outputs = if can_play && codec.has_output() {
        Some(codec.prepare_output(line, OUTPUT_TAG)?)
    } else {
        None
    };
    let records = can_record && codec.has_input();
    if records {
        codec.prepare_input(line, INPUT_TAG)?;
    }
    Ok((outputs, records))
}

impl<T> Side<T> {
    /// `create` riceve la memoria e il suo indirizzo per la scheda.
    fn new(
        control: &Control,
        controller: &Controller,
        stream: Stream,
        create: fn(Registers, u64) -> T,
    ) -> Result<Self, Error> {
        let (sound, memory) = share(control, controller, STREAM_LENGTH)?;
        Ok(Self {
            stream,
            memory,
            sound: create(sound, memory),
        })
    }
}

impl HdaCard {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
        let (start, length) = control.map_registers(REGION)?;
        // SAFETY: i registri restano accessibili fino alla fine del programma.
        let registers = unsafe { Registers::new(start, length) };
        let controller = Controller::new(registers)
            .ok_or(Error::Unusable("registri della scheda audio mancanti"))?;
        // Prima di concedere memoria alla scheda, che il kernel può non aver ripristinato.
        controller.reset();
        wait_until(|| controller.is_reset())?;
        nova_rt::sleep(POLL)?;
        controller.leave_reset();
        wait_until(|| controller.is_active())?;
        nova_rt::sleep(CODEC_DELAY)?;

        let (memory, address) = share(&control, &controller, Commands::LENGTH)?;
        Commands::rewind(&controller);
        // Alcune schede non lo confermano, e dopo il ripristino la fila è già all'inizio.
        let _ = wait_until(|| Commands::is_rewound(&controller));
        Commands::finish_rewind(&controller);
        wait_until(|| !Commands::is_rewound(&controller))?;
        let mut link = Link {
            commands: Commands::new(&controller, memory, address),
            notices: 0,
        };
        let mut output = None;
        let mut has_input = false;
        for address in controller.codecs() {
            let line = &mut link.to(address);
            // Un codec che non risponde non impedisce di usare gli altri.
            if let Ok(outputs) = prepare(line, output.is_none(), !has_input) {
                output = output.or(outputs.0.map(|outputs| (address, outputs)));
                has_input |= outputs.1;
            }
        }
        let codec = output;
        let output = match controller.output() {
            Some(stream) if codec.is_some() => {
                Some(Side::new(&control, &controller, stream, Playback::new)?)
            }
            _ => None,
        };
        let input = match controller.input() {
            Some(stream) if has_input => {
                Some(Side::new(&control, &controller, stream, Capture::new)?)
            }
            _ => None,
        };
        let interrupt = control.connect_interrupt(0)?;
        controller.start();
        Ok(Self {
            controller,
            link,
            output,
            codec,
            input,
            finished: 0,
            data: [0; PERIOD_LENGTH],
            interrupt,
            _control: control,
        })
    }
}

impl Drop for HdaCard {
    fn drop(&mut self) {
        // Da qui la scheda non usa più la memoria.
        self.controller.reset();
    }
}

impl Device for HdaCard {
    fn events(&self) -> Events<'_> {
        [Some(&self.interrupt.0), None]
    }

    fn update(&mut self) -> Result<(), Error> {
        self.controller.acknowledge();
        while self.link.receive().is_some() {}
        let notices = core::mem::take(&mut self.link.notices);
        if let Some((codec, outputs)) = &self.codec
            && notices >> codec & 1 != 0
        {
            outputs.update(&mut self.link.to(*codec))?;
        }
        let Some(side) = &mut self.output else {
            return Ok(());
        };
        if side.sound.is_running() {
            self.finished += side.sound.update(side.stream.position());
        }
        if side.sound.can_stop() {
            reset(&side.stream)?;
            side.sound.set_stopped();
        }
        Ok(())
    }
}

impl Card for HdaCard {
    fn has(&self, direction: Direction) -> bool {
        match direction {
            Direction::Playback => self.output.is_some(),
            Direction::Capture => self.input.is_some(),
        }
    }

    fn open(&mut self, direction: Direction) -> Result<bool, Error> {
        // I codec restano pronti dall'avvio del driver.
        if let (Direction::Capture, Some(side)) = (direction, &mut self.input) {
            reset(&side.stream)?;
            side.sound.set_stopped();
            side.stream.prepare(side.memory, INPUT_TAG);
            side.stream.start();
        }
        Ok(true)
    }

    fn close(&mut self, direction: Direction) -> Result<(), Error> {
        match (direction, &mut self.output, &mut self.input) {
            // Continua in silenzio: la scheda può non aver ancora emesso ciò che ha già letto.
            (Direction::Playback, Some(side), _) => {
                side.sound.clear();
                self.finished = 0;
            }
            (Direction::Capture, _, Some(side)) => reset(&side.stream)?,
            _ => {}
        }
        Ok(())
    }

    fn play(&mut self, port: &mut Receiver) -> Moved {
        let Some(side) = &mut self.output else {
            return Ok(Ok(()));
        };
        for _ in 0..core::mem::take(&mut self.finished) {
            port.finish();
        }
        let mut moved = false;
        while side.sound.has_room() {
            match port.take_bytes(&mut self.data) {
                Ok(true) => {
                    if side.sound.is_running() {
                        // Dall'ultima lettura può essere passato molto tempo.
                        self.finished += side.sound.update(side.stream.position());
                    }
                    side.sound.push(&self.data);
                }
                Ok(false) => break,
                Err(broken) => return Ok(Err(broken)),
            }
            moved = true;
        }
        if moved && !side.sound.is_running() {
            side.stream.prepare(side.memory, OUTPUT_TAG);
            side.stream.start();
            side.sound.set_running();
        }
        Ok(Ok(()))
    }

    fn record(&mut self, port: &mut Sender) -> Moved {
        let Some(side) = &mut self.input else {
            return Ok(Ok(()));
        };
        while side.sound.take(&mut self.data, || side.stream.position()) {
            // Senza posto nella porta il periodo va perso.
            if let Err(broken) = port.send_bytes(&self.data) {
                return Ok(Err(broken));
            }
        }
        Ok(Ok(()))
    }
}
