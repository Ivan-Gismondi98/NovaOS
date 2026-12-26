//! Testo con cui un profilo si salva, si esporta e si importa.
//!
//! Un file si accetta per intero o si rifiuta: applicarne una parte darebbe un
//! comportamento che nessuno ha scelto.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use crate::interaction::{name_of, value_of};
use crate::{Binding, Context, Operation, Problem, Profile, Scope, Thresholds};

const HEADER: &str = "nova-interazione 1";
/// Dimensione massima di un file importato, in byte.
pub const MAX_FILE_SIZE: usize = 64 * 1024;

const CONTEXTS: [(&str, Context); 5] = [
    ("shell", Context::Shell),
    ("elemento", Context::Item),
    ("finestra", Context::Window),
    ("desktop", Context::Desktop),
    ("contenuto", Context::Content),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    TooLarge,
    /// Il file non è un profilo o usa una versione non supportata.
    Version,
    /// Riga non riconosciuta, ripetuta o fuori posto; la prima è la 1.
    Line(usize),
    Missing(&'static str),
    Profile(Problem),
}

impl fmt::Display for FormatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(formatter, "il file supera {MAX_FILE_SIZE} byte"),
            Self::Version => formatter.write_str("formato o versione non supportati"),
            Self::Line(number) => write!(formatter, "riga {number} non valida"),
            Self::Missing(name) => write!(formatter, "manca la voce {name}"),
            Self::Profile(problem) => problem.fmt(formatter),
        }
    }
}

impl core::error::Error for FormatError {}

/// Valori numerici del file. L'ordine è quello in cui compaiono.
const SETTINGS: [&str; 12] = [
    "scorrimento-naturale",
    "pressione-1",
    "pressione-2",
    "pressione-3",
    "pressione-4",
    "doppio-clic",
    "tocco",
    "conteggio-dita",
    "movimento",
    "swipe",
    "pinch",
    "rotazione",
];

impl Profile {
    pub fn to_text(&self) -> String {
        let limits = self.thresholds;
        let [first, second, third, fourth] = limits.hold;
        let values = [
            u32::from(self.natural_scroll),
            first,
            second,
            third,
            fourth,
            limits.double_click,
            limits.tap,
            limits.settle,
            limits.movement.into(),
            limits.swipe.into(),
            limits.pinch.into(),
            limits.rotation.into(),
        ];
        let mut text = String::new();
        // La scrittura in una stringa non può fallire.
        let _ = write!(text, "{HEADER}\nnome {}\n", self.name);
        for (name, value) in SETTINGS.iter().zip(values) {
            let _ = writeln!(text, "{name} {value}");
        }
        for binding in &self.bindings {
            text.push_str("associa ");
            if let Some(application) = &binding.scope.application {
                let _ = write!(text, "app={application} ");
            }
            if let Some(context) = binding.scope.context {
                let _ = write!(text, "in={} ", name_of(&CONTEXTS, context));
            }
            let _ = writeln!(text, "{} {}", binding.interaction, binding.operation.name());
        }
        text
    }

    pub fn from_text(text: &str) -> Result<Self, FormatError> {
        if text.len() > MAX_FILE_SIZE {
            return Err(FormatError::TooLarge);
        }
        let mut lines = (1..).zip(text.lines());
        if lines.next().is_none_or(|(_, line)| line != HEADER) {
            return Err(FormatError::Version);
        }
        let mut name = None;
        let mut values = [None; SETTINGS.len()];
        let mut bindings = Vec::new();
        for (number, line) in lines {
            let error = FormatError::Line(number);
            let (key, value) = line.split_once(' ').ok_or(error.clone())?;
            if key == "associa" {
                bindings.push(parse_binding(value).ok_or(error)?);
            } else if key == "nome" && name.is_none() {
                name = Some(value.to_owned());
            } else {
                let slot = SETTINGS
                    .iter()
                    .position(|setting| *setting == key)
                    .map(|index| &mut values[index])
                    .filter(|slot| slot.is_none())
                    .ok_or(error.clone())?;
                *slot = Some(value.parse::<u32>().map_err(|_| error)?);
            }
        }
        if let Some(index) = values.iter().position(Option::is_none) {
            return Err(FormatError::Missing(SETTINGS[index]));
        }
        let [
            natural,
            first,
            second,
            third,
            fourth,
            double_click,
            tap,
            settle,
            movement,
            swipe,
            pinch,
            rotation,
        ] = values.map(Option::unwrap_or_default);
        // Un valore troppo grande resta fuori dai limiti e viene rifiutato dalla verifica.
        let small = |value: u32| u16::try_from(value).unwrap_or(u16::MAX);
        let profile = Self {
            name: name.ok_or(FormatError::Missing("nome"))?,
            thresholds: Thresholds {
                hold: [first, second, third, fourth],
                double_click,
                tap,
                settle,
                movement: small(movement),
                swipe: small(swipe),
                pinch: small(pinch),
                rotation: small(rotation),
            },
            natural_scroll: match natural {
                0 => false,
                1 => true,
                _ => return Err(FormatError::Profile(Problem::Threshold(SETTINGS[0]))),
            },
            bindings,
        };
        profile.verify().map_err(FormatError::Profile)?;
        Ok(profile)
    }
}

fn parse_binding(text: &str) -> Option<Binding> {
    let mut words = text.split(' ').peekable();
    let application = words
        .next_if(|word| word.starts_with("app="))
        .map(|word| word["app=".len()..].to_owned());
    let context = match words.next_if(|word| word.starts_with("in=")) {
        Some(word) => Some(value_of(&CONTEXTS, &word["in=".len()..])?),
        None => None,
    };
    let interaction = words.next()?.parse().ok()?;
    let operation = Operation::from_name(words.next()?)?;
    words.next().is_none().then_some(Binding {
        scope: Scope {
            application,
            context,
        },
        interaction,
        operation,
    })
}
