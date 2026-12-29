//! Ciò che accompagna ogni messaggio: la descrizione in partenza e le informazioni in arrivo.

use crate::bus::bits;
use crate::queues::{COMMAND, DESCRIPTION};

/// Velocità di trasmissione, nella numerazione della scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rate {
    /// 1 Mb/s, la prima del Wi-Fi: solo a 2,4 GHz.
    M1 = 0,
    M6 = 4,
    M12 = 6,
    M24 = 8,
    M36 = 9,
    M54 = 11,
}

impl Rate {
    /// La più alta che un segnale di quella forza regge con un buon margine.
    pub(crate) fn for_signal(signal: i8) -> Self {
        match signal {
            -60.. => Self::M54,
            -68..-60 => Self::M36,
            -75..-68 => Self::M24,
            -82..-75 => Self::M12,
            _ => Self::M6,
        }
    }
}

/// Coda interna della scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Data = 0,
    Beacon = 16,
    Management = 18,
    Commands = 19,
}

/// Velocità di un messaggio, e chi lo numera.
#[derive(Clone, Copy, Debug)]
struct Radio {
    rate: Rate,
    is_for_many: bool,
    /// Numero progressivo, per i dati. Gli altri li numera la scheda.
    number: Option<u16>,
}

/// Descrizione di un messaggio in partenza.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Description {
    length: usize,
    selection: Selection,
    /// Assente nei comandi, che la scheda non trasmette.
    radio: Option<Radio>,
}

impl Description {
    pub(crate) fn command() -> Self {
        Self {
            length: COMMAND,
            selection: Selection::Commands,
            radio: None,
        }
    }

    /// Un messaggio radio, oppure una parte del programma, che segue la stessa strada.
    pub(crate) fn frame(frame: &[u8], selection: Selection, rate: Rate) -> Self {
        let number = match (selection, frame.get(22..24)) {
            (Selection::Data, Some(&[low, high])) => Some(u16::from_le_bytes([low, high]) >> 4),
            _ => None,
        };
        Self {
            length: frame.len(),
            selection,
            radio: Some(Radio {
                rate,
                is_for_many: frame.get(4).is_some_and(|byte| byte & 1 != 0),
                number,
            }),
        }
    }

    pub(crate) fn encode(self) -> [u8; DESCRIPTION] {
        let mut words = [0_u32; DESCRIPTION / 4];
        words[0] = self.length as u32;
        words[1] = (self.selection as u32) << 8;
        if let Some(radio) = self.radio {
            // Un messaggio intero, subito dopo la descrizione.
            words[0] |= (DESCRIPTION as u32) << 16;
            words[0] |= u32::from(radio.is_for_many) << 24 | 1 << 26;
            match radio.number {
                Some(number) => words[9] = u32::from(number) << 12,
                None => {
                    words[0] |= 1 << 31;
                    words[8] = 1 << 15;
                }
            }
            // Famiglia della velocità: prima generazione, seconda, oppure entrambe.
            let family = match (radio.number, radio.rate) {
                (Some(_), _) => 6,
                (None, Rate::M1) => 8,
                (None, _) => 7,
            };
            words[1] |= family << 16;
            // Velocità scelta dal driver. Solo i dati, ripetuti senza successo, passano a velocità più basse.
            words[3] = 1 << 8;
            if radio.number.is_none() {
                words[3] |= 1 << 10;
            }
            words[4] = radio.rate as u32;
        }
        let mut bytes = [0; DESCRIPTION];
        for (target, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *target = word.to_le_bytes();
        }
        bytes
    }
}

/// Byte di informazioni prima di ogni messaggio ricevuto.
pub(crate) const INFORMATION: usize = 24;

/// Informazioni su un messaggio ricevuto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Information {
    length: usize,
    /// Byte di misure del segnale, prima del messaggio.
    measures: usize,
    shift: usize,
    has_measures: bool,
    is_damaged: bool,
    /// Non è un messaggio radio: lo manda il programma della scheda.
    is_report: bool,
}

impl Information {
    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let word = |index: usize| {
            let bytes = data.get(index * 4..index * 4 + 4)?;
            Some(u32::from_le_bytes(bytes.try_into().ok()?))
        };
        let (first, third) = (word(0)?, word(2)?);
        Some(Self {
            length: (first & bits(0..=13)) as usize,
            measures: (first >> 16 & 0xf) as usize * 8,
            shift: (first >> 24 & 3) as usize,
            has_measures: first & 1 << 26 != 0,
            is_damaged: first & 1 << 14 != 0,
            is_report: third & 1 << 28 != 0,
        })
    }

    /// Fine del messaggio, dall'inizio delle informazioni.
    pub(crate) fn end(&self) -> usize {
        INFORMATION + self.measures + self.shift + self.length
    }
}

/// Byte della somma di controllo in fondo a ogni messaggio radio, già verificata dalla scheda.
const CHECKSUM: usize = 4;
/// Segnale più debole che la scheda dichiara.
const FAINT: i8 = -120;

/// Messaggio radio, e forza del segnale, dai byte ricevuti. `None` se sono altro, o sono incompleti o danneggiati.
pub(crate) fn decode(data: &[u8], variant: u8) -> Option<(&[u8], i8)> {
    let information = Information::decode(data)?;
    if information.is_damaged || information.is_report {
        return None;
    }
    let start = information.end() - information.length;
    let frame = data.get(start..information.end())?;
    let frame = frame.get(..frame.len().checked_sub(CHECKSUM)?)?;
    let measures = data.get(INFORMATION + information.shift..start)?;
    let signal = if information.has_measures {
        signal(measures, variant)
    } else {
        FAINT
    };
    Some((frame, signal))
}

/// Forza del segnale in dBm.
fn signal(measures: &[u8], variant: u8) -> i8 {
    /// Guadagno dell'amplificatore in ingresso, per posizione.
    const FIRST: [i8; 8] = [22, 8, -6, -22, -31, -40, -46, -52];
    const OTHERS: [i8; 16] = [
        10, 6, 2, -2, -6, -10, -14, -17, -20, -24, -28, -31, -34, -37, -40, -44,
    ];
    let Some(measures) = measures.first_chunk::<16>() else {
        return FAINT;
    };
    match measures[0] & 0xf {
        // Prima generazione, solo a 2,4 GHz: si ricava dalla posizione degli amplificatori.
        0 => {
            let (variable, input) = (measures[13], measures[14]);
            let position = usize::from(variable >> 5 | (input >> 7) << 3);
            let gains: &[i8] = if variant == 0 { &FIRST } else { &OTHERS };
            match gains.get(position) {
                Some(gain) => gain - 2 * (variable & 0x1f).cast_signed(),
                None => FAINT,
            }
        }
        1 => i16::from(measures[1])
            .saturating_sub(110)
            .clamp(FAINT.into(), 0) as i8,
        _ => FAINT,
    }
}
