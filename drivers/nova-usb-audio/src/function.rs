use nova_sound::RATE;
use nova_usb::{Configuration, Endpoint, Transfer, descriptor};

use crate::{CLASS, Format};

/// Sottoclassi: interfaccia di controllo e interfaccia con il suono.
const CONTROL: u8 = 1;
const STREAMING: u8 = 2;

/// Descrizioni dell'interfaccia di controllo.
const HEADER: u8 = 1;
const INPUT_TERMINAL: u8 = 2;
const OUTPUT_TERMINAL: u8 = 3;
const MIXER: u8 = 4;
const SELECTOR: u8 = 5;
const FEATURE: u8 = 6;
const PROCESSING: u8 = 7;
const EXTENSION: u8 = 8;

/// Descrizioni di un'interfaccia con il suono, e dei suoi canali di dati.
const GENERAL: u8 = 1;
const FORMAT_TYPE: u8 = 2;

const VERSION_1: u16 = 0x0100;
/// Il suono arriva dal computer o vi è diretto.
const USB: u16 = 0x0101;
/// Numeri interi, un valore per volta.
const PCM: u16 = 1;

/// Unità attraversate tra il computer e una presa, al massimo. Un dispositivo può descriverne una fila circolare.
const MAX_DEPTH: usize = 8;
const MAX_CONTROLS: usize = 12;

/// Regolazione da fare perché il suono passi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// Il canale 0 di un regolatore vale per tutti.
    Mute {
        unit: u8,
        channel: u8,
    },
    Volume {
        unit: u8,
        channel: u8,
    },
    /// Ingresso di un selettore, da 1.
    Select {
        unit: u8,
        input: u8,
    },
}

/// Suono in una direzione, con le proprietà della variante scelta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream {
    pub interface: u8,
    /// Variante dell'interfaccia. La numero 0 spegne il suono.
    pub alternate: u8,
    pub format: Format,
    pub endpoint: Endpoint,
    /// Il dispositivo accetta altre frequenze: va scelta quella giusta.
    pub has_rate: bool,
    /// Canale con cui il dispositivo comunica quanti campioni consuma.
    pub feedback: Option<Endpoint>,
}

/// Ciò che offre un dispositivo audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    /// Interfaccia a cui inviare le regolazioni.
    pub interface: u8,
    pub playback: Option<Stream>,
    pub capture: Option<Stream>,
    controls: [Option<Control>; MAX_CONTROLS],
}

impl Function {
    /// Cerca il suono che il sistema sa usare. `None` se non ce n'è.
    #[must_use]
    pub fn read(configuration: &Configuration<'_>) -> Option<Self> {
        let units = Units::find(configuration)?;
        let mut controls = Controls::default();
        let mut best = |is_input| {
            let streams = streams(configuration);
            let streams = streams.filter(|(_, stream)| stream.endpoint.is_input == is_input);
            let mut routes = streams.filter_map(|(terminal, stream)| {
                let mut route = Controls::default();
                let is_connected = units.connect(terminal, is_input, &mut route);
                is_connected.then_some((stream, route))
            });
            let first = routes.next()?;
            // A parità vale la prima.
            let (stream, route) = routes.fold(first, |best, next| {
                if cost(&next.0) < cost(&best.0) {
                    next
                } else {
                    best
                }
            });
            route
                .0
                .into_iter()
                .flatten()
                .for_each(|control| controls.add(control));
            Some(stream)
        };
        let (playback, capture) = (best(false), best(true));
        (playback.is_some() || capture.is_some()).then_some(Self {
            interface: units.interface,
            playback,
            capture,
            controls: controls.0,
        })
    }

    #[must_use]
    pub fn control(&self, index: usize) -> Option<Control> {
        *self.controls.get(index)?
    }
}

/// Preferisce due canali, poi i pacchetti più corti: il suono ha comunque 16 bit.
fn cost(stream: &Stream) -> (bool, usize) {
    let format = stream.format;
    (format.channels != 2, format.frame_length())
}

#[derive(Default)]
struct Controls([Option<Control>; MAX_CONTROLS]);

impl Controls {
    fn add(&mut self, control: Control) {
        if !self.0.contains(&Some(control))
            && let Some(free) = self.0.iter_mut().find(|place| place.is_none())
        {
            *free = Some(control);
        }
    }
}

/// Interfaccia a cui appartiene una descrizione: numero, variante, classe e sottoclasse.
type Owner = [u8; 4];

/// Descrizioni di una configurazione, ciascuna con la sua interfaccia. Quella dell'interfaccia precede le sue.
fn owned<'a>(
    configuration: &Configuration<'a>,
) -> impl Iterator<Item = (Owner, &'a [u8])> + use<'a> {
    configuration.descriptors().scan([0; 4], |owner, data| {
        if let [
            _,
            descriptor::INTERFACE,
            number,
            alternate,
            _,
            class,
            subclass,
            ..,
        ] = *data
        {
            *owner = [number, alternate, class, subclass];
        }
        Some((*owner, data))
    })
}

/// Terminali e unità che il suono attraversa dentro il dispositivo.
struct Units<'a> {
    configuration: Configuration<'a>,
    interface: u8,
}

impl<'a> Units<'a> {
    fn find(configuration: &Configuration<'a>) -> Option<Self> {
        let interface = owned(configuration).find_map(|(owner, data)| match (owner, data) {
            ([number, 0, CLASS, CONTROL], [_, descriptor::AUDIO, HEADER, low, high, ..]) => {
                (u16::from_le_bytes([*low, *high]) == VERSION_1).then_some(number)
            }
            _ => None,
        })?;
        Some(Self {
            configuration: *configuration,
            interface,
        })
    }

    /// Descrizioni, senza la lunghezza e il tipo generale: cominciano dal tipo di unità e dal suo numero.
    fn all(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let interface = self.interface;
        owned(&self.configuration).filter_map(move |(owner, data)| {
            let is_own = owner == [interface, 0, CLASS, CONTROL];
            match data {
                [_, descriptor::AUDIO, unit @ ..] if is_own => Some(unit),
                _ => None,
            }
        })
    }

    /// Cerca le regolazioni tra il terminale del computer, a cui è collegato un canale di dati, e le prese. Falso se non
    /// c'è un percorso.
    fn connect(&self, terminal: u8, is_input: bool, controls: &mut Controls) -> bool {
        // Un dispositivo ostile può descrivere percorsi senza fine.
        let mut budget = 64;
        let mut outputs = self.all().filter_map(|unit| match *unit {
            [OUTPUT_TERMINAL, id, low, high, _, source, ..] => {
                Some((id, u16::from_le_bytes([low, high]), source))
            }
            _ => None,
        });
        if is_input {
            let output = outputs.find(|(id, kind, _)| *id == terminal && *kind == USB);
            return output.is_some_and(|(_, _, source)| {
                self.search(source, None, MAX_DEPTH, &mut budget, controls)
            });
        }
        // Casse e cuffie possono avere regolazioni diverse: servono tutte.
        let mut is_connected = false;
        for (_, kind, source) in outputs {
            is_connected |= kind != USB
                && self.search(source, Some(terminal), MAX_DEPTH, &mut budget, controls);
        }
        is_connected
    }

    /// Risale il percorso da un'unità. `terminal` è quello del computer; senza, vale qualunque presa.
    fn search(
        &self,
        id: u8,
        terminal: Option<u8>,
        depth: usize,
        budget: &mut usize,
        controls: &mut Controls,
    ) -> bool {
        if depth == 0 || *budget == 0 {
            return false;
        }
        *budget -= 1;
        let is_unit = |unit: &&[u8]| unit.get(1) == Some(&id) && unit[0] != HEADER;
        let Some(unit) = self.all().find(is_unit) else {
            return false;
        };
        let mut search = |source| self.search(source, terminal, depth - 1, budget, controls);
        match *unit {
            [INPUT_TERMINAL, _, low, high, ..] => {
                let is_usb = u16::from_le_bytes([low, high]) == USB;
                is_usb == terminal.is_some() && terminal.is_none_or(|terminal| terminal == id)
            }
            [FEATURE, _, source, size, ref known @ ..] if size > 0 => {
                if !search(source) {
                    return false;
                }
                // L'ultimo byte è un nome.
                let channels = known.split_last().map_or(&[][..], |(_, channels)| channels);
                for (channel, known) in (0..).zip(channels.chunks_exact(size.into())) {
                    if known[0] & 1 != 0 {
                        controls.add(Control::Mute { unit: id, channel });
                    }
                    if known[0] & 2 != 0 {
                        controls.add(Control::Volume { unit: id, channel });
                    }
                }
                true
            }
            [kind @ (MIXER | SELECTOR), _, count, ref sources @ ..]
            | [
                kind @ (PROCESSING | EXTENSION),
                _,
                _,
                _,
                count,
                ref sources @ ..,
            ] => {
                let sources = (1..=count).zip(sources);
                let mut sources = sources.filter(|(_, source)| search(**source));
                let Some((input, _)) = sources.next() else {
                    return false;
                };
                if kind == SELECTOR {
                    controls.add(Control::Select { unit: id, input });
                }
                true
            }
            _ => false,
        }
    }
}

/// Varianti utilizzabili di ogni interfaccia con il suono, con il terminale a cui sono collegate.
fn streams<'a>(configuration: &Configuration<'a>) -> impl Iterator<Item = (u8, Stream)> + use<'a> {
    let mut all = owned(configuration).peekable();
    core::iter::from_fn(move || {
        loop {
            let (owner, _) = *all.peek()?;
            let mut variant = Variant::default();
            while let Some((_, data)) = all.next_if(|(next, _)| *next == owner) {
                variant.read(data);
            }
            let [interface, alternate, class, subclass] = owner;
            if [class, subclass] != [CLASS, STREAMING] || alternate == 0 {
                continue;
            }
            if let Some(stream) = variant.finish(interface, alternate) {
                return Some(stream);
            }
        }
    })
}

/// Descrizioni di una variante, man mano che si leggono.
#[derive(Default)]
struct Variant {
    /// Numero del terminale, se il suono è nella forma prevista.
    terminal: Option<u8>,
    format: Option<Format>,
    /// Canali di dati, e se accettano altre frequenze.
    endpoints: [Option<(Endpoint, bool)>; 2],
}

impl Variant {
    fn read(&mut self, data: &[u8]) {
        match *data {
            [_, descriptor::AUDIO, GENERAL, terminal, _, low, high, ..] => {
                let is_supported = u16::from_le_bytes([low, high]) == PCM;
                self.terminal = is_supported.then_some(terminal);
            }
            [
                _,
                descriptor::AUDIO,
                FORMAT_TYPE,
                1,
                channels @ 1..=8,
                width @ 2..=4,
                _,
                count,
                ref rates @ ..,
            ] => {
                let has_rate = has_rate(count, rates);
                self.format = has_rate.then_some(Format { channels, width });
            }
            [_, descriptor::AUDIO_ENDPOINT, GENERAL, attributes, ..] => {
                let known = self.endpoints.iter_mut().flatten().last();
                if let Some((_, has_rate)) = known {
                    *has_rate = attributes & 1 != 0;
                }
            }
            [_, descriptor::ENDPOINT, ..] => {
                let endpoint = Endpoint::read(data);
                let endpoint = endpoint.filter(|found| found.transfer == Transfer::Isochronous);
                let free = self.endpoints.iter_mut().find(|place| place.is_none());
                if let (Some(endpoint), Some(free)) = (endpoint, free) {
                    *free = Some((endpoint, false));
                }
            }
            _ => {}
        }
    }

    fn finish(self, interface: u8, alternate: u8) -> Option<(u8, Stream)> {
        let [Some((endpoint, has_rate)), other] = self.endpoints else {
            return None;
        };
        // Il canale opposto a quello del suono è la risposta del dispositivo. Per un microfono non serve.
        let feedback = other
            .map(|(other, _)| other)
            .filter(|other| !endpoint.is_input && other.is_input);
        Some((
            self.terminal?,
            Stream {
                interface,
                alternate,
                format: self.format?,
                endpoint,
                has_rate,
                feedback,
            },
        ))
    }
}

/// Vero se tra le frequenze c'è [`RATE`]. Se `count` è zero sono tutte quelle tra le prime due.
fn has_rate(count: u8, rates: &[u8]) -> bool {
    let (rates, _) = rates.as_chunks::<3>();
    let mut rates = rates
        .iter()
        .map(|&[a, b, c]| u32::from_le_bytes([a, b, c, 0]));
    if count == 0 {
        let (Some(lowest), Some(highest)) = (rates.next(), rates.next()) else {
            return false;
        };
        return (lowest..=highest).contains(&RATE);
    }
    rates.take(count.into()).any(|rate| rate == RATE)
}
