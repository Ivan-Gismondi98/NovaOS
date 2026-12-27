//! Descrizione di un codec e percorsi del suono al suo interno.
//!
//! Un codec è un grafo di nodi: convertitori, mixer, selettori e prese. Ogni computer ne ha uno diverso, ma
//! tutti si descrivono allo stesso modo. Qui si cerca, per ogni presa utile, un percorso che la colleghi a un
//! convertitore, e si preparano i nodi che attraversa.

/// Comando per un nodo, senza l'indirizzo del codec.
pub type Verb = u32;

/// Campioni a 48000 al secondo, di 16 bit, su due canali.
pub(crate) const FORMAT: u16 = 1 << 4 | 1;

const PARAMETER: u32 = 0xf00;
const GET_CONNECTIONS: u32 = 0xf02;
const GET_SENSE: u32 = 0xf09;
const GET_DEFAULT: u32 = 0xf1c;
const SELECT: u32 = 0x701;
const SET_POWER: u32 = 0x705;
const SET_STREAM: u32 = 0x706;
const SET_PIN: u32 = 0x707;
const SET_NOTICES: u32 = 0x708;
const SET_AMPLIFIER_POWER: u32 = 0x70c;
/// Comandi con 16 bit di dati.
const SET_FORMAT: u32 = 0x2;
const SET_VOLUME: u32 = 0x3;

/// Parametri di un nodo.
mod parameter {
    pub(super) const CHILDREN: u32 = 0x04;
    pub(super) const GROUP: u32 = 0x05;
    pub(super) const WIDGET: u32 = 0x09;
    pub(super) const RATES: u32 = 0x0a;
    pub(super) const FORMATS: u32 = 0x0b;
    pub(super) const PIN: u32 = 0x0c;
    pub(super) const INPUT_VOLUME: u32 = 0x0d;
    pub(super) const CONNECTIONS: u32 = 0x0e;
    pub(super) const OUTPUT_VOLUME: u32 = 0x12;
}

/// Bit che attivano una presa.
const PIN_HEADPHONES: u8 = 1 << 7;
const PIN_OUTPUT: u8 = 1 << 6;
const PIN_INPUT: u8 = 1 << 5;

/// I codec dei computer ne hanno meno di 60.
const MAX_WIDGETS: usize = 80;
const MAX_CONNECTIONS: usize = 16;
/// Nodi di un percorso: i codec reali ne usano al massimo cinque.
const MAX_PATH: usize = 6;
const MAX_OUTPUTS: usize = 8;

/// Chi porta i comandi al codec e ne restituisce le risposte.
pub trait Ask {
    type Error;

    fn ask(&mut self, verb: Verb) -> Result<u32, Self::Error>;
}

fn verb(node: u8, verb: u32, data: u8) -> Verb {
    u32::from(node) << 20 | verb << 8 | u32::from(data)
}

fn long_verb(node: u8, verb: u32, data: u16) -> Verb {
    u32::from(node) << 20 | verb << 16 | u32::from(data)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Output,
    Input,
    Mixer,
    Selector,
    Pin,
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Widget {
    node: u8,
    kind: Kind,
    /// Vero per i convertitori che accettano il formato usato qui, e per tutti gli altri nodi.
    is_suitable: bool,
    can_notify: bool,
    /// Descrizione dei volumi d'ingresso e d'uscita, [`NO_VOLUME`] se non esistono.
    volumes: [u32; 2],
    /// Funzioni di una presa e suo uso, scritto da chi ha costruito il computer.
    pin: u32,
    usage: u32,
    connections: [u8; MAX_CONNECTIONS],
    connection_count: u8,
}

/// Un volume vero ha un bit riservato a zero.
const NO_VOLUME: u32 = u32::MAX;

const INPUT: usize = 0;
const OUTPUT: usize = 1;

/// Uso di una presa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Device {
    LineOut,
    Speaker,
    Headphones,
    LineIn,
    Microphone,
}

impl Widget {
    fn connections(&self) -> &[u8] {
        &self.connections[..usize::from(self.connection_count)]
    }

    /// Dispositivo analogico collegato alla presa. `None` se la presa non esiste o è digitale.
    fn device(&self) -> Option<Device> {
        const NOTHING: u32 = 1;
        if self.kind != Kind::Pin || self.usage >> 30 == NOTHING {
            return None;
        }
        match self.usage >> 20 & 0xf {
            0x0 => Some(Device::LineOut),
            0x1 => Some(Device::Speaker),
            0x2 => Some(Device::Headphones),
            0x8 => Some(Device::LineIn),
            0xa => Some(Device::Microphone),
            _ => None,
        }
    }

    /// Vero se il dispositivo è dentro il computer, senza presa.
    fn is_built_in(&self) -> bool {
        self.usage >> 30 == 2
    }

    /// Vero se un percorso verso questo tipo di nodo può finire qui.
    fn can_end(&self, kind: Kind) -> bool {
        const CAN_RECORD: u32 = 1 << 5;
        match kind {
            Kind::Pin => self.pin & CAN_RECORD != 0 && self.device().is_some(),
            _ => self.is_suitable,
        }
    }

    /// Vero se la presa sa dire quando è in uso.
    fn has_sense(&self) -> bool {
        const IGNORED: u32 = 1 << 8;
        self.pin & 1 << 2 != 0 && self.usage & IGNORED == 0 && !self.is_built_in()
    }
}

/// Percorso tra una presa e un convertitore: posizione di ogni nodo nell'elenco e ingresso scelto per arrivare al
/// successivo.
#[derive(Clone, Copy, Debug, Default)]
struct Path {
    steps: [(u8, u8); MAX_PATH],
    length: usize,
}

impl Path {
    /// Ricostruisce il percorso dalla fine. `None` se è troppo lungo.
    fn trace(start: usize, end: usize, origins: &[(u8, u8); MAX_WIDGETS]) -> Option<Self> {
        let mut path = Self::default();
        let mut step = (end as u8, 0);
        loop {
            *path.steps.get_mut(path.length)? = step;
            path.length += 1;
            if usize::from(step.0) == start {
                break;
            }
            step = origins[usize::from(step.0)];
        }
        path.steps[..path.length].reverse();
        Some(path)
    }

    fn steps(&self) -> &[(u8, u8)] {
        &self.steps[..self.length]
    }

    fn last(&self) -> Option<usize> {
        self.steps().last().map(|(index, _)| usize::from(*index))
    }
}

/// Codec analizzato. È grande: serve solo a prepararlo.
#[derive(Debug)]
pub struct Codec {
    widgets: [Option<Widget>; MAX_WIDGETS],
    outputs: [Path; MAX_OUTPUTS],
    output_count: usize,
    input: Option<Path>,
}

impl Codec {
    /// Legge la descrizione di un codec e ne accende i nodi. `None` se non elabora suoni, come quello di un modem.
    ///
    /// I valori strani non sono errori: i nodi che non si capiscono restano fuori dai percorsi.
    pub fn read<A: Ask>(ask: &mut A) -> Result<Option<Self>, A::Error> {
        for group in children(ask, 0)? {
            const AUDIO: u32 = 1;
            if get(ask, group, parameter::GROUP)? & 0xff != AUDIO {
                continue;
            }
            ask.ask(verb(group, SET_POWER, 0))?;
            let defaults = Defaults {
                rates: get(ask, group, parameter::RATES)?,
                formats: get(ask, group, parameter::FORMATS)?,
                volumes: [
                    get(ask, group, parameter::INPUT_VOLUME)?,
                    get(ask, group, parameter::OUTPUT_VOLUME)?,
                ],
            };
            let mut codec = Self {
                widgets: [None; MAX_WIDGETS],
                outputs: [Path::default(); MAX_OUTPUTS],
                output_count: 0,
                input: None,
            };
            for (place, node) in codec.widgets.iter_mut().zip(children(ask, group)?) {
                *place = Some(read_widget(ask, node, &defaults)?);
            }
            codec.find_outputs();
            codec.input = codec.find_input();
            return Ok(Some(codec));
        }
        Ok(None)
    }

    #[must_use]
    pub fn has_output(&self) -> bool {
        self.output_count > 0
    }

    #[must_use]
    pub fn has_input(&self) -> bool {
        self.input.is_some()
    }

    fn widgets(&self) -> impl Iterator<Item = (usize, &Widget)> {
        let widgets = self.widgets.iter().enumerate();
        widgets.filter_map(|(index, widget)| Some((index, widget.as_ref()?)))
    }

    fn widget(&self, index: impl Into<usize>) -> Option<&Widget> {
        self.widgets.get(index.into())?.as_ref()
    }

    /// Collega ogni uscita a un convertitore, se possibile a uno tutto suo: quelli in comune funzionano
    /// ugualmente, perché il suono è lo stesso.
    fn find_outputs(&mut self) {
        const CAN_PLAY: u32 = 1 << 4;
        let mut used = 0_u128;
        for index in 0..MAX_WIDGETS {
            let Some(widget) = self.widget(index) else {
                continue;
            };
            let is_output = matches!(
                widget.device(),
                Some(Device::LineOut | Device::Speaker | Device::Headphones)
            );
            if !is_output || widget.pin & CAN_PLAY == 0 || self.output_count == MAX_OUTPUTS {
                continue;
            }
            let path = self
                .find(index, Kind::Output, used)
                .or_else(|| self.find(index, Kind::Output, 0));
            if let Some(path) = path {
                used |= path.last().map_or(0, |index| 1 << index);
                self.outputs[self.output_count] = path;
                self.output_count += 1;
            }
        }
    }

    /// Sceglie da dove registrare: prima il microfono del computer, poi quello esterno, poi l'ingresso di linea.
    fn find_input(&self) -> Option<Path> {
        let rank = |path: &Path| {
            let pin = path.last().and_then(|index| self.widget(index))?;
            match pin.device()? {
                Device::Microphone if pin.is_built_in() => Some(3),
                Device::Microphone => Some(2),
                Device::LineIn => Some(1),
                _ => None,
            }
        };
        let converters = self
            .widgets()
            .filter(|(_, widget)| widget.kind == Kind::Input && widget.is_suitable);
        // Ogni ricerca esclude le prese già trovate dallo stesso convertitore.
        converters
            .flat_map(|(start, _)| {
                let mut found = 0_u128;
                core::iter::from_fn(move || {
                    let path = self.find(start, Kind::Pin, found)?;
                    found |= path.last().map_or(0, |index| 1 << index);
                    Some(path)
                })
            })
            .filter(|path| rank(path).is_some())
            // A parità vince il primo.
            .reduce(|best, path| {
                if rank(&path) > rank(&best) {
                    path
                } else {
                    best
                }
            })
    }

    /// Percorso più breve dal nodo `start` a uno del tipo cercato, seguendo gli ingressi. `excluded` contiene i nodi
    /// finali da evitare.
    fn find(&self, start: usize, wanted: Kind, excluded: u128) -> Option<Path> {
        // Nodo da cui si è arrivati a ciascuno, e suo ingresso.
        let mut origins = [(0_u8, 0_u8); MAX_WIDGETS];
        let mut queue = [0_u8; MAX_WIDGETS];
        let mut visited = 1_u128 << start;
        queue[0] = start as u8;
        let (mut next, mut end) = (0, 1);
        while next < end {
            let from = queue[next];
            next += 1;
            for (input, node) in self.widget(from)?.connections().iter().enumerate() {
                let found = self.widgets().find(|(_, widget)| widget.node == *node);
                let Some((index, widget)) = found.filter(|(index, _)| visited >> index & 1 == 0)
                else {
                    continue;
                };
                visited |= 1 << index;
                origins[index] = (from, input as u8);
                if widget.kind == wanted {
                    if widget.can_end(wanted) && excluded >> index & 1 == 0 {
                        return Path::trace(start, index, &origins);
                    }
                } else if matches!(widget.kind, Kind::Mixer | Kind::Selector) {
                    queue[end] = index as u8;
                    end += 1;
                }
            }
        }
        None
    }

    /// Prepara i percorsi di riproduzione per il flusso `tag` e accende le uscite.
    pub fn prepare_output<A: Ask>(&self, ask: &mut A, tag: u8) -> Result<Outputs, A::Error> {
        let mut outputs = Outputs::default();
        let paths = &self.outputs[..self.output_count];
        for path in paths {
            self.silence(ask, path)?;
        }
        for (path, output) in paths.iter().zip(&mut outputs.pins) {
            for (step, (index, input)) in path.steps().iter().enumerate() {
                let Some(widget) = self.widget(*index) else {
                    continue;
                };
                let is_converter = step + 1 == path.length;
                if !is_converter {
                    open(ask, widget, *input)?;
                }
                set_volume(ask, widget, OUTPUT, 0, true)?;
                if is_converter {
                    connect(ask, widget, tag)?;
                }
            }
            let pin = path.steps().first();
            if let Some(pin) = pin.and_then(|(index, _)| self.widget(*index)) {
                const HAS_AMPLIFIER: u32 = 1 << 16;
                const ON: u8 = 1 << 1;
                if pin.pin & HAS_AMPLIFIER != 0 {
                    ask.ask(verb(pin.node, SET_AMPLIFIER_POWER, ON))?;
                }
                if pin.has_sense() && pin.can_notify {
                    ask.ask(verb(pin.node, SET_NOTICES, 1 << 7 | tag))?;
                }
                const CAN_DRIVE_HEADPHONES: u32 = 1 << 3;
                *output = Some(Output {
                    node: pin.node,
                    device: pin.device(),
                    has_sense: pin.has_sense(),
                    is_powerful: pin.pin & CAN_DRIVE_HEADPHONES != 0,
                });
            }
        }
        outputs.update(ask)?;
        Ok(outputs)
    }

    /// Prepara il percorso di registrazione per il flusso `tag`.
    pub fn prepare_input<A: Ask>(&self, ask: &mut A, tag: u8) -> Result<(), A::Error> {
        let Some(path) = &self.input else {
            return Ok(());
        };
        self.silence(ask, path)?;
        for (step, (index, input)) in path.steps().iter().enumerate() {
            let Some(widget) = self.widget(*index) else {
                continue;
            };
            if step + 1 == path.length {
                // Amplificare il microfono è una scelta dell'utente.
                set_volume(ask, widget, INPUT, 0, true)?;
                ask.ask(verb(widget.node, SET_PIN, PIN_INPUT | supply(widget)))?;
                continue;
            }
            open(ask, widget, *input)?;
            if step == 0 {
                connect(ask, widget, tag)?;
            } else {
                set_volume(ask, widget, OUTPUT, 0, true)?;
            }
        }
        Ok(())
    }

    /// Chiude tutti gli ingressi dei mixer di un percorso: porterebbero altri suoni, come quello del microfono.
    fn silence<A: Ask>(&self, ask: &mut A, path: &Path) -> Result<(), A::Error> {
        for (index, _) in path.steps() {
            if let Some(widget) = self.widget(*index).filter(|it| it.kind == Kind::Mixer) {
                for input in 0..widget.connection_count {
                    set_volume(ask, widget, INPUT, input, false)?;
                }
            }
        }
        Ok(())
    }
}

/// Uscite accese di un codec.
#[derive(Clone, Copy, Debug, Default)]
pub struct Outputs {
    pins: [Option<Output>; MAX_OUTPUTS],
}

#[derive(Clone, Copy, Debug)]
struct Output {
    node: u8,
    device: Option<Device>,
    has_sense: bool,
    /// Vero se ha la potenza richiesta dalle cuffie.
    is_powerful: bool,
}

impl Outputs {
    /// Con le cuffie collegate spegne gli altoparlanti. Va chiamata dopo ogni avviso del codec.
    pub fn update<A: Ask>(&self, ask: &mut A) -> Result<(), A::Error> {
        let mut has_headphones = false;
        for pin in self.pins.iter().flatten() {
            if pin.device == Some(Device::Headphones) && pin.has_sense {
                has_headphones |= ask.ask(verb(pin.node, GET_SENSE, 0))? >> 31 != 0;
            }
        }
        for pin in self.pins.iter().flatten() {
            let state = match pin.device {
                Some(Device::Speaker) if has_headphones => 0,
                Some(Device::Headphones) if pin.is_powerful => PIN_OUTPUT | PIN_HEADPHONES,
                _ => PIN_OUTPUT,
            };
            ask.ask(verb(pin.node, SET_PIN, state))?;
        }
        Ok(())
    }
}

/// Valori comuni ai nodi che non ne hanno di propri.
struct Defaults {
    rates: u32,
    formats: u32,
    volumes: [u32; 2],
}

fn get<A: Ask>(ask: &mut A, node: u8, parameter: u32) -> Result<u32, A::Error> {
    ask.ask(verb(node, PARAMETER, parameter as u8))
}

/// Nodi che appartengono a un altro.
fn children<A: Ask>(ask: &mut A, node: u8) -> Result<impl Iterator<Item = u8> + use<A>, A::Error> {
    let children = get(ask, node, parameter::CHILDREN)?;
    let start = children >> 16 & 0xff;
    let nodes = start..start + (children & 0xff);
    // Il nodo zero è il codec stesso, e oltre 127 il numero non entra in un comando.
    Ok(nodes.filter_map(|node| {
        u8::try_from(node)
            .ok()
            .filter(|node| (1..128).contains(node))
    }))
}

fn read_widget<A: Ask>(ask: &mut A, node: u8, defaults: &Defaults) -> Result<Widget, A::Error> {
    const HAS_VOLUME: [u32; 2] = [1 << 1, 1 << 2];
    const OWN_VOLUME: u32 = 1 << 3;
    const OWN_FORMAT: u32 = 1 << 4;
    const CAN_NOTIFY: u32 = 1 << 7;
    const HAS_CONNECTIONS: u32 = 1 << 8;
    const IS_DIGITAL: u32 = 1 << 9;
    const HAS_POWER: u32 = 1 << 10;

    let capabilities = get(ask, node, parameter::WIDGET)?;
    let has = |bit: u32| capabilities & bit != 0;
    if has(HAS_POWER) {
        ask.ask(verb(node, SET_POWER, 0))?;
    }
    let kind = match capabilities >> 20 & 0xf {
        0 => Kind::Output,
        1 => Kind::Input,
        2 => Kind::Mixer,
        3 => Kind::Selector,
        4 => Kind::Pin,
        _ => Kind::Other,
    };
    let mut widget = Widget {
        node,
        kind,
        is_suitable: true,
        can_notify: has(CAN_NOTIFY),
        volumes: [NO_VOLUME; 2],
        pin: 0,
        usage: 0,
        connections: [0; MAX_CONNECTIONS],
        connection_count: 0,
    };
    if matches!(kind, Kind::Output | Kind::Input) {
        let (rates, formats) = if has(OWN_FORMAT) {
            let rates = get(ask, node, parameter::RATES)?;
            (rates, get(ask, node, parameter::FORMATS)?)
        } else {
            (defaults.rates, defaults.formats)
        };
        const IS_48000: u32 = 1 << 6;
        const IS_16_BITS: u32 = 1 << 17;
        const IS_STEREO: u32 = 1;
        const IS_PLAIN: u32 = 1;
        widget.is_suitable = !has(IS_DIGITAL)
            && has(IS_STEREO)
            && rates & IS_48000 != 0
            && rates & IS_16_BITS != 0
            && formats & IS_PLAIN != 0;
    }
    if kind == Kind::Pin {
        widget.pin = get(ask, node, parameter::PIN)?;
        widget.usage = ask.ask(verb(node, GET_DEFAULT, 0))?;
    }
    let sources = [parameter::INPUT_VOLUME, parameter::OUTPUT_VOLUME];
    for (side, source) in sources.into_iter().enumerate() {
        if has(HAS_VOLUME[side]) {
            widget.volumes[side] = if has(OWN_VOLUME) {
                get(ask, node, source)?
            } else {
                defaults.volumes[side]
            };
        }
    }
    if has(HAS_CONNECTIONS) {
        read_connections(ask, &mut widget)?;
    }
    Ok(widget)
}

fn read_connections<A: Ask>(ask: &mut A, widget: &mut Widget) -> Result<(), A::Error> {
    let length = get(ask, widget.node, parameter::CONNECTIONS)?;
    // Ogni risposta contiene quattro numeri di 8 bit, oppure due di 16. Il bit più alto indica che tutti i nodi dal
    // precedente a questo sono collegati.
    let (count, bits) = (length & 0x7f, if length & 0x80 == 0 { 8 } else { 16 });
    let per_answer = 32 / bits;
    let mut previous = 0;
    let mut answer = 0;
    for index in 0..count {
        let position = index % per_answer;
        if position == 0 {
            answer = ask.ask(verb(widget.node, GET_CONNECTIONS, index as u8))?;
        }
        let value = answer >> (position * bits);
        let node = value & ((1 << (bits - 1)) - 1);
        let is_range = value >> (bits - 1) & 1 != 0;
        let first = if is_range { previous + 1 } else { node };
        for node in first..=node {
            // Gli ingressi oltre il massimo non si usano, ma gli altri conservano il proprio numero.
            let next = usize::from(widget.connection_count);
            let Some(place) = widget.connections.get_mut(next) else {
                return Ok(());
            };
            *place = u8::try_from(node).unwrap_or(0);
            widget.connection_count += 1;
        }
        previous = node;
    }
    Ok(())
}

/// Fa passare il suono da un ingresso di un nodo.
fn open<A: Ask>(ask: &mut A, widget: &Widget, input: u8) -> Result<(), A::Error> {
    let is_mixer = widget.kind == Kind::Mixer;
    if !is_mixer && widget.connection_count > 1 {
        ask.ask(verb(widget.node, SELECT, input))?;
    }
    // L'ingresso di una presa serve solo a registrare. I convertitori hanno un volume solo.
    let input = match widget.kind {
        Kind::Pin => return Ok(()),
        Kind::Input => 0,
        _ => input,
    };
    set_volume(ask, widget, INPUT, input, true)
}

/// Porta un volume al valore che non cambia il suono, oppure lo azzera.
fn set_volume<A: Ask>(
    ask: &mut A,
    widget: &Widget,
    side: usize,
    input: u8,
    is_audible: bool,
) -> Result<(), A::Error> {
    let volume = widget.volumes[side];
    if volume == NO_VOLUME {
        return Ok(());
    }
    const SILENT: u16 = 1 << 7;
    const BOTH_CHANNELS: u16 = 1 << 13 | 1 << 12;
    const SIDES: [u16; 2] = [1 << 14, 1 << 15];
    let level = if is_audible {
        // Il volume neutro non può superare il massimo.
        (volume & 0x7f).min(volume >> 8 & 0x7f) as u16
    } else {
        SILENT
    };
    let input = u16::from(input & 0xf) << 8;
    let data = SIDES[side] | BOTH_CHANNELS | input | level;
    ask.ask(long_verb(widget.node, SET_VOLUME, data))?;
    Ok(())
}

/// Collega un convertitore al flusso `tag`, dal primo canale.
fn connect<A: Ask>(ask: &mut A, widget: &Widget, tag: u8) -> Result<(), A::Error> {
    ask.ask(long_verb(widget.node, SET_FORMAT, FORMAT))?;
    ask.ask(verb(widget.node, SET_STREAM, tag << 4))?;
    Ok(())
}

/// Tensione per un microfono esterno, tra quelle che la presa sa fornire.
fn supply(pin: &Widget) -> u8 {
    if pin.device() != Some(Device::Microphone) {
        return 0;
    }
    match pin.pin >> 8 & 0xff {
        levels if levels & 1 << 4 != 0 => 4,
        levels if levels & 1 << 1 != 0 => 1,
        _ => 0,
    }
}
