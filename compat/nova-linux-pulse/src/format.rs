//! Formati del suono: il codice di PulseAudio, e la descrizione a parole che alcuni programmi preferiscono.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use nova_linux_abi::{Samples, SoundFormat};

use crate::tags::{Properties, Specification};

/// Campioni senza compressione.
const PLAIN: u8 = 1;
const SAMPLES: &str = "format.sample_format";
const RATE: &str = "format.rate";
const CHANNELS: &str = "format.channels";
/// Codici e nomi di PulseAudio.
const KINDS: [(u8, &str, Samples); 6] = [
    (0, "u8", Samples::Byte),
    (3, "s16le", Samples::Short),
    (5, "float32le", Samples::Float),
    (7, "s32le", Samples::Long),
    (9, "s24le", Samples::Packed),
    (11, "s24-32le", Samples::Padded),
];

/// Il formato, se è tra quelli che si sanno convertire.
pub(crate) fn convert(wanted: Specification) -> Option<SoundFormat> {
    let (.., samples) = KINDS.into_iter().find(|(code, ..)| *code == wanted.code)?;
    let is_known = matches!(wanted.channels, 1 | 2) && SoundFormat::RATES.contains(&wanted.rate);
    is_known.then_some(SoundFormat {
        samples,
        is_stereo: wanted.channels == 2,
        rate: wanted.rate,
    })
}

/// Il primo formato che va bene tra quelli proposti a parole.
pub(crate) fn choose(proposals: &[(u8, Properties)]) -> Option<Specification> {
    proposals.iter().find_map(|(encoding, properties)| {
        let value = |name: &str| {
            let (_, value) = properties.iter().find(|(key, _)| key == name)?;
            core::str::from_utf8(value).ok()
        };
        // Un valore può essere anche un elenco o un intervallo: vale il primo che va bene.
        let numbers = |name| {
            let text = value(name).unwrap_or_default();
            text.split(|letter: char| !letter.is_ascii_digit())
                .filter_map(|part| part.parse::<u32>().ok())
        };
        let found = Specification {
            code: match value(SAMPLES) {
                Some(names) => names.split('"').find_map(|name| {
                    let (code, ..) = KINDS.into_iter().find(|(_, known, _)| *known == name)?;
                    Some(code)
                })?,
                None => 3,
            },
            channels: match value(CHANNELS) {
                Some(_) => numbers(CHANNELS).find(|count| matches!(count, 1 | 2))? as u8,
                None => 2,
            },
            rate: match value(RATE) {
                Some(_) => numbers(RATE).find(|rate| SoundFormat::RATES.contains(rate))?,
                None => 48_000,
            },
        };
        (*encoding == PLAIN).then_some(found)
    })
}

/// La descrizione a parole di un formato.
pub(crate) fn describe(format: Specification) -> (u8, Properties) {
    let name = KINDS.into_iter().find(|(code, ..)| *code == format.code);
    let name = name.map_or("", |(_, name, _)| name);
    let positions = if format.channels == 1 {
        "\"mono\""
    } else {
        "\"front-left,front-right\""
    };
    let properties = [
        (SAMPLES, format!("\"{name}\"")),
        (RATE, format!("{}", format.rate)),
        (CHANNELS, format!("{}", format.channels)),
        ("format.channel_map", positions.into()),
    ];
    let end_with_zero = |text: String| text.bytes().chain([0]).collect::<Vec<_>>();
    let properties = properties
        .into_iter()
        .map(|(key, value)| (key.into(), end_with_zero(value)));
    (PLAIN, properties.collect())
}

/// Posizioni dei canali: uno al centro, oppure sinistra e destra.
pub(crate) fn positions(channels: u8) -> &'static [u8] {
    if channels == 1 { &[0] } else { &[1, 2] }
}
