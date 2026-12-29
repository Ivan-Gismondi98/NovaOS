//! Cuffie, casse e microfoni collegati.
//!
//! Il suono viaggia in pacchetti a intervalli fissi, e il controller ne ha sempre alcuni in attesa: se ne occupa `queue`.
//! Qui si prepara il dispositivo, si accende e si spegne il suono e si consegnano i dispositivi ai client.

mod queue;

use core::time::Duration;

use nova_driver::{Error, Group, MAX_MESSAGE, Reply, Request};
use nova_registers::Registers;
use nova_rt::device::Control as DeviceControl;
use nova_rt::ipc::Handle;
use nova_sound::{Direction, Name};
use nova_sound_port::{Receiver, Sender};
use nova_sound_server::{Card, Moved, Server};
use nova_usb::{Configuration, Endpoint, Request as ControlRequest, first_language, read_text};
use nova_usb_audio::{
    Control, Function, Stream, read_highest_volume, select, set_mute, set_rate, set_volume,
};
use nova_xhci::{Command, Location, Outcome, PAGE, Ring, Speed};

use crate::controller::Controller;
use crate::host::{Host, Shared, allocate};
use queue::{Queue, Room};

/// Dispositivi audio usati insieme, al massimo.
pub(crate) const MAX_SOUNDS: usize = 2;
/// Ogni dispositivo ha una pagina per i dati delle richieste, poi lo spazio delle due direzioni.
const PAGES: usize = 1 + 2 * Queue::PAGES;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
/// Tempo in cui esce ciò che il controller ha già ricevuto.
const DRAIN: Duration = Duration::from_millis(60);

/// Passo che richiede una risposta del dispositivo.
#[derive(Clone, Copy)]
enum Step {
    /// Legge le lingue del testo con questo numero, poi il testo, che è il nome.
    ReadLanguages(u8),
    ReadName(u8, u16),
    /// Una delle regolazioni di [`Function::control`]. Per un volume legge il più alto.
    Adjust(usize),
    /// Imposta il volume di quella regolazione.
    SetVolume(usize, i16),
    TurnOn(Direction),
    SetRate(Direction),
    TurnOff(Direction),
}

/// Che cosa aspetta un passo, con l'indirizzo del lavoro.
#[derive(Clone, Copy)]
enum Wait {
    Answer(u64),
    /// Il dispositivo ha rifiutato: il canale di controllo va riattivato con due comandi.
    Restart(u64),
    Skip(u64),
}

#[derive(Clone, Copy)]
enum State {
    /// Il suono è spento: il dispositivo non occupa il collegamento e il microfono non ascolta.
    Off,
    /// Acceso, ma la frequenza è ancora da scegliere.
    Unset,
    On,
    /// Finisce di emettere ciò che ha ricevuto, fino a questo istante.
    Draining(Duration),
}

struct Side {
    stream: Stream,
    state: State,
    /// Un client usa questa direzione.
    is_wanted: bool,
    queue: Queue,
}

pub(crate) struct Sound {
    slot: u8,
    port: Location,
    function: Function,
    controller: Controller,
    /// Dati delle richieste e loro indirizzo per il controller.
    data: Registers,
    data_address: u64,
    name: Name,
    /// Prossimo passo per leggere il nome.
    naming: Option<Step>,
    /// Prossima regolazione. Quando sono finite il dispositivo si può usare.
    next: usize,
    is_ready: bool,
    /// Volume appena letto, da impostare.
    volume: Option<(usize, i16)>,
    pending: Option<(Step, Wait)>,
    outcome: Option<Outcome>,
    deadline: Duration,
    /// Nell'ordine di [`Direction`].
    sides: [Option<Side>; 2],
    /// Assente finché il dispositivo non è attivo, e quando non funziona più.
    is_active: bool,
}

impl Sound {
    pub(crate) fn port(&self) -> Location {
        self.port
    }

    fn side(&mut self, direction: Direction) -> Option<&mut Side> {
        self.sides[direction as usize].as_mut()
    }

    fn deadline(&self) -> Option<Duration> {
        if !self.is_active {
            return None;
        }
        let request = self.pending.map(|_| self.deadline);
        let sides = self.sides.iter().flatten();
        let sides = sides.filter_map(|side| match side.state {
            State::Draining(end) => Some(end),
            State::On => side.queue.deadline(),
            _ => None,
        });
        sides.chain(request).min()
    }

    fn next_step(&mut self) -> Option<Step> {
        if let Some((index, volume)) = self.volume.take() {
            return Some(Step::SetVolume(index, volume));
        }
        if let Some(step) = self.naming.take() {
            return Some(step);
        }
        if !self.is_ready {
            return self
                .function
                .control(self.next)
                .map(|_| Step::Adjust(self.next));
        }
        let now = nova_rt::now();
        for direction in Direction::ALL {
            let Some(side) = self.side(direction) else {
                continue;
            };
            match (side.state, side.is_wanted) {
                (State::Off, true) => return Some(Step::TurnOn(direction)),
                (State::Unset, true) => return Some(Step::SetRate(direction)),
                (State::Unset, false) => return Some(Step::TurnOff(direction)),
                (State::On, false) => side.state = State::Draining(now + DRAIN),
                (State::Draining(_), true) => side.state = State::On,
                (State::Draining(end), false) if now >= end => {
                    return Some(Step::TurnOff(direction));
                }
                _ => {}
            }
        }
        None
    }

    /// Richiesta di un passo, con i dati da inviare già in memoria. `None` se il passo non serve.
    fn request(&mut self, step: Step) -> Option<ControlRequest> {
        let interface = self.function.interface;
        let data = self.data;
        let write = |request: ControlRequest, source: &[u8]| {
            data.write_bytes(0, source);
            request
        };
        // Il dispositivo può inviare meno byte: gli altri non devono sembrare suoi.
        let read = |request| write(request, &[0; ControlRequest::TEXT_LENGTH as usize]);
        Some(match step {
            Step::ReadLanguages(_) => read(ControlRequest::read_languages()),
            Step::ReadName(number, language) => read(ControlRequest::read_text(number, language)),
            Step::Adjust(index) => match self.function.control(index)? {
                Control::Mute { unit, channel } => {
                    let (request, data) = set_mute(interface, unit, channel, false);
                    write(request, &data)
                }
                Control::Volume { unit, channel } => read_highest_volume(interface, unit, channel),
                Control::Select { unit, input } => {
                    let (request, data) = select(interface, unit, input);
                    write(request, &data)
                }
            },
            Step::SetVolume(index, volume) => {
                let Control::Volume { unit, channel } = self.function.control(index)? else {
                    return None;
                };
                let (request, data) = set_volume(interface, unit, channel, volume);
                write(request, &data)
            }
            Step::TurnOn(direction) => {
                let stream = self.side(direction)?.stream;
                ControlRequest::set_interface(stream.interface, stream.alternate)
            }
            Step::SetRate(direction) => {
                let stream = self.side(direction)?.stream;
                let (request, data) = set_rate(&stream.endpoint);
                stream.has_rate.then(|| write(request, &data))?
            }
            Step::TurnOff(direction) => {
                ControlRequest::set_interface(self.side(direction)?.stream.interface, 0)
            }
        })
    }

    /// Un passo è finito; `is_done` è falso se il dispositivo lo ha rifiutato.
    fn finish(&mut self, step: Step, is_done: bool) -> Result<(), &'static str> {
        match step {
            // Senza nome il dispositivo funziona lo stesso.
            Step::ReadLanguages(_) | Step::ReadName(..) if !is_done => {}
            Step::ReadLanguages(number) => {
                let language = first_language(&self.text());
                self.naming = language.map(|language| Step::ReadName(number, language));
            }
            Step::ReadName(..) => self.name = Name::new(read_text(&self.text())),
            Step::Adjust(index) => {
                self.next = index + 1;
                let control = self.function.control(index);
                if is_done && matches!(control, Some(Control::Volume { .. })) {
                    let mut highest = [0; 2];
                    self.data.read_bytes(0, &mut highest);
                    // Zero non altera il suono; di più lo amplifica.
                    self.volume = Some((index, i16::from_le_bytes(highest).min(0)));
                }
            }
            // Senza una regolazione resta quella scelta dal dispositivo.
            Step::SetVolume(..) => {}
            Step::TurnOn(_) if !is_done => return Err("il dispositivo rifiuta il suono"),
            Step::TurnOn(direction) => {
                if let Some(side) = self.side(direction) {
                    side.state = State::Unset;
                }
            }
            // Chi ha una sola frequenza può rifiutare di sceglierla.
            Step::SetRate(direction) => {
                let (slot, controller) = (self.slot, self.controller);
                if let Some(side) = self.side(direction) {
                    side.state = State::On;
                    side.queue.start(&controller, slot);
                }
            }
            Step::TurnOff(direction) => {
                if let Some(side) = self.side(direction) {
                    side.state = State::Off;
                }
            }
        }
        Ok(())
    }

    /// Risposta a una richiesta di un testo.
    fn text(&self) -> [u8; ControlRequest::TEXT_LENGTH as usize] {
        let mut text = [0; ControlRequest::TEXT_LENGTH as usize];
        self.data.read_bytes(0, &mut text);
        text
    }

    fn await_work(&mut self, step: Step, wait: Wait) {
        (self.pending, self.outcome) = (Some((step, wait)), None);
        self.deadline = nova_rt::now() + REQUEST_TIMEOUT;
    }

    /// Prosegue finché non c'è qualcosa da aspettare. L'errore interno riguarda il dispositivo, che va riconosciuto da
    /// capo.
    pub(crate) fn advance(&mut self, host: &mut Host) -> Result<Result<(), &'static str>, Error> {
        while self.is_active {
            let result = match self.advance_once(host)? {
                Ok(true) => continue,
                Ok(false) => Ok(()),
                Err(reason) => {
                    self.is_active = false;
                    Err(reason)
                }
            };
            return Ok(result);
        }
        Ok(Ok(()))
    }

    /// Falso se bisogna aspettare.
    fn advance_once(&mut self, host: &mut Host) -> Result<Result<bool, &'static str>, Error> {
        let now = nova_rt::now();
        let (slot, endpoint) = (self.slot, 1);
        let Some((step, wait)) = self.pending else {
            let Some(step) = self.next_step() else {
                if !self.is_ready {
                    self.is_ready = true;
                    host.sounds.group.announce();
                    return Ok(Ok(true));
                }
                let mut sides = self.sides.iter().flatten();
                let is_stuck = sides.any(|side| {
                    let deadline = side.queue.deadline();
                    matches!(side.state, State::On) && deadline.is_some_and(|end| now >= end)
                });
                return Ok(if is_stuck {
                    Err("il suono si è fermato")
                } else {
                    Ok(false)
                });
            };
            let Some(request) = self.request(step) else {
                return Ok(self.finish(step, true).map(|()| true));
            };
            let [_, status] = host.request_with(slot, request, self.data_address)?;
            self.await_work(step, Wait::Answer(status));
            return Ok(Ok(false));
        };
        let Some(outcome) = self.outcome.take() else {
            return Ok(if now >= self.deadline {
                Err("il dispositivo non risponde")
            } else {
                Ok(false)
            });
        };
        Ok(match (wait, outcome) {
            (Wait::Answer(_), Outcome::Done) => {
                self.pending = None;
                self.finish(step, true).map(|()| true)
            }
            (Wait::Answer(_), Outcome::Stalled) => {
                let work = host.command(Command::Restart { slot, endpoint });
                self.await_work(step, Wait::Restart(work));
                Ok(false)
            }
            (Wait::Restart(_), Outcome::Done) => {
                let Some(device) = host.device(slot) else {
                    return Ok(Err("dispositivo assente"));
                };
                let position = device.control.position();
                let work = host.command(Command::Skip {
                    slot,
                    endpoint,
                    position,
                });
                self.await_work(step, Wait::Skip(work));
                Ok(false)
            }
            (Wait::Skip(_), Outcome::Done) => {
                self.pending = None;
                self.finish(step, false).map(|()| true)
            }
            _ => Err("richiesta non riuscita"),
        })
    }
}

/// Il dispositivo accende il suono con i passi di [`Sound::advance`]: fino ad allora i periodi restano nella porta.
impl Card for Sound {
    fn has(&self, direction: Direction) -> bool {
        self.sides[direction as usize].is_some()
    }

    fn name(&self) -> Name {
        self.name
    }

    fn open(&mut self, direction: Direction) -> Result<bool, Error> {
        let side = self.side(direction);
        Ok(side.is_some_and(|side| {
            side.is_wanted = true;
            true
        }))
    }

    fn close(&mut self, direction: Direction) -> Result<(), Error> {
        if let Some(side) = self.side(direction) {
            side.is_wanted = false;
            side.queue.clear();
        }
        Ok(())
    }

    fn play(&mut self, port: &mut Receiver) -> Moved {
        let (controller, slot) = (self.controller, self.slot);
        Ok(match self.side(Direction::Playback) {
            Some(side) if matches!(side.state, State::On) => {
                side.queue.play(port, &controller, slot)
            }
            _ => Ok(()),
        })
    }

    fn record(&mut self, port: &mut Sender) -> Moved {
        let (controller, slot) = (self.controller, self.slot);
        Ok(match self.side(Direction::Capture) {
            Some(side) if matches!(side.state, State::On) => {
                side.queue.record(port, &controller, slot)
            }
            _ => Ok(()),
        })
    }
}

pub(crate) struct Sounds {
    memory: Shared,
    pub(crate) list: &'static mut [Option<Sound>; MAX_SOUNDS],
    /// Posti per il suono, uno per direzione. Assenti quelli in uso.
    rooms: [[Option<Room>; 2]; MAX_SOUNDS],
    servers: [Server; MAX_SOUNDS],
    group: Group,
}

impl Sounds {
    pub(crate) fn new(control: &DeviceControl) -> Result<Self, Error> {
        let [a, b, c, d] = Room::create()?.map(Some);
        Ok(Self {
            rooms: [[a, b], [c, d]],
            memory: Shared::new(control.map_memory(MAX_SOUNDS * PAGES * PAGE)?),
            list: allocate()?,
            servers: Default::default(),
            group: Group::default(),
        })
    }

    /// Riserva un posto al suono di un dispositivo, il cui nome è nel testo con questo numero. Falso se non ne ha di adatto o se i posti sono finiti.
    pub(crate) fn add(
        &mut self,
        slot: u8,
        (port, speed): (Location, Speed),
        controller: Controller,
        configuration: &Configuration<'_>,
        name: u8,
    ) -> Result<bool, Error> {
        let index = self.list.iter().position(Option::is_none);
        let (Some(function), Some(index)) = (Function::read(configuration), index) else {
            return Ok(false);
        };
        let start = index * PAGES;
        let (data, data_address) = self.memory.page(start)?;
        let mut sides = [None, None];
        for (side, stream) in [function.playback, function.capture]
            .into_iter()
            .enumerate()
        {
            let Some(stream) = stream else {
                continue;
            };
            let start = start + 1 + side * Queue::PAGES;
            let room = &mut self.rooms[index][side];
            let queue = Queue::new(&self.memory, start, &stream, speed, room)?;
            sides[side] = queue.map(|queue| Side {
                stream,
                state: State::Off,
                is_wanted: false,
                queue,
            });
        }
        if sides.iter().all(Option::is_none) {
            return Ok(false);
        }
        self.list[index] = Some(Sound {
            slot,
            port,
            function,
            controller,
            data,
            data_address,
            name: Name::EMPTY,
            naming: (name != 0).then_some(Step::ReadLanguages(name)),
            next: 0,
            is_ready: false,
            volume: None,
            pending: None,
            outcome: None,
            deadline: Duration::ZERO,
            sides,
            is_active: false,
        });
        Ok(true)
    }

    fn sound(&mut self, slot: u8) -> Option<&mut Sound> {
        let mut sounds = self.list.iter_mut().flatten();
        sounds.find(|sound| sound.slot == slot)
    }

    /// Canali di un dispositivo, da descrivere al controller.
    pub(crate) fn endpoints(&self, slot: u8) -> impl Iterator<Item = (Endpoint, &Ring)> {
        let sounds = self.list.iter().flatten();
        let sounds = sounds.filter(move |sound| sound.slot == slot);
        let sides = sounds.flat_map(|sound| sound.sides.iter().flatten());
        sides.flat_map(|side| side.queue.endpoints())
    }

    /// Il dispositivo è attivo: comincia a regolarlo. Falso se non ha un suono.
    pub(crate) fn start(&mut self, slot: u8) -> bool {
        let sound = self.sound(slot);
        sound.is_some_and(|sound| {
            sound.is_active = true;
            true
        })
    }

    /// Il dispositivo non c'è più, e il controller non ne usa la memoria.
    pub(crate) fn remove(&mut self, slot: u8) {
        for index in 0..MAX_SOUNDS {
            let place = &mut self.list[index];
            if let Some(sound) = place.take_if(|sound| sound.slot == slot) {
                for (side, room) in sound.sides.into_iter().zip(&mut self.rooms[index]) {
                    if let Some(side) = side {
                        *room = Some(side.queue.into_room());
                    }
                }
                self.servers[index] = Server::default();
                // I canali si chiudono con le prossime azioni.
                let _ = self.group.remove(index);
            }
        }
    }

    pub(crate) fn command_done(&mut self, work: u64, outcome: Outcome) {
        for sound in self.list.iter_mut().flatten() {
            if let Some((_, Wait::Restart(known) | Wait::Skip(known))) = sound.pending
                && known == work
            {
                sound.outcome = Some(outcome);
            }
        }
    }

    /// È finita una parte di una richiesta di controllo.
    pub(crate) fn request_done(&mut self, slot: u8, work: u64, outcome: Outcome) {
        if let Some(sound) = self.sound(slot)
            && let Some((_, Wait::Answer(status))) = sound.pending
            // Dopo un rifiuto le parti successive non arrivano.
            && (work == status || outcome != Outcome::Done)
        {
            sound.outcome = Some(outcome);
        }
    }

    /// Vero se il trasferimento riguarda un canale con il suono. Un pacchetto perso non è un errore: è già tardi per
    /// inviarlo di nuovo.
    pub(crate) fn transfer_done(
        &mut self,
        (slot, endpoint): (u8, u8),
        work: u64,
        outcome: Outcome,
        left: u32,
    ) -> bool {
        let Some(sound) = self.sound(slot) else {
            return false;
        };
        let mut sides = sound.sides.iter_mut().flatten();
        sides.any(|side| side.queue.complete(endpoint, work, outcome, left))
    }

    pub(crate) fn deadline(&self) -> Option<Duration> {
        let now = self.group.has_closing().then_some(Duration::ZERO);
        let sounds = self.list.iter().flatten();
        now.into_iter()
            .chain(sounds.filter_map(Sound::deadline))
            .min()
    }

    /// Passa i periodi tra i client e i dispositivi.
    pub(crate) fn update(&mut self) -> Result<(), Error> {
        for (sound, server) in self.list.iter_mut().zip(&mut self.servers) {
            if let Some(sound) = sound {
                server.update(sound)?;
            }
        }
        Ok(())
    }

    pub(crate) fn events(&self) -> impl Iterator<Item = &Handle> {
        self.servers.iter().flat_map(Server::events)
    }

    pub(crate) fn next_closing(&mut self) -> Option<usize> {
        self.group.next_closing()
    }

    pub(crate) fn is_client(&self, client: usize) -> bool {
        self.group.unit(client).is_some()
    }

    pub(crate) fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        if let Some(index) = self.group.unit(client)
            && let Some(sound) = &mut self.list[index]
        {
            self.servers[index].disconnect(sound, client)?;
        }
        self.group.disconnect(client);
        Ok(())
    }

    /// Richiesta di chi usa un dispositivo.
    pub(crate) fn handle(
        &mut self,
        request: &Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let index = self.group.unit(request.client);
        let found = index.and_then(|index| Some((index, self.list[index].as_mut()?)));
        let Some((index, sound)) = found else {
            // Il dispositivo non c'è più e il canale sta per chiudersi.
            return Ok(Reply::new(nova_sound::reply::REFUSED));
        };
        self.servers[index].handle(sound, request, buffer)
    }

    /// Richiesta di chi cerca dispositivi, vedere [`nova_sound::removable`].
    pub(crate) fn offer(&mut self, request: &Request) -> Reply {
        let sounds = self.list.iter().enumerate();
        let ready = sounds.filter_map(|(index, sound)| {
            let sound = sound.as_ref()?;
            (sound.is_ready && sound.is_active).then_some(index)
        });
        self.group.offer(request, ready)
    }
}
