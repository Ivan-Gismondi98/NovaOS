//! Radio: impostazioni di partenza, canale, potenza e sensibilità. Canali larghi 20 MHz, una sola antenna.

use crate::Failure;
use crate::bus::{Access, Bus, bits};
use crate::settings::{Power, Settings};
use crate::tables;

/// Primo canale a 5 GHz.
pub(crate) const FIRST_HIGH: u8 = 36;
/// Sensibilità della ricezione.
const GAIN: u16 = 0xc50;
const GAIN_MASK: u32 = 0x7f;

/// Valori letti dopo le tabelle, da rimettere a ogni cambio di canale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Radio {
    /// Filtro di trasmissione della prima generazione.
    filter: [u32; 3],
    /// Sensibilità attuale, e soglia di partenza per la prima generazione.
    gain: u8,
    threshold: u8,
    /// Livello della soglia, da 0 a 4.
    level: u8,
    /// Media dei falsi allarmi della prima generazione.
    alarms: Option<u32>,
}

/// Accende la radio e carica le impostazioni del costruttore.
pub(crate) fn prepare(bus: &mut impl Bus, settings: &Settings, cut: u8) -> Radio {
    const ENABLES: u16 = 0x02;
    const SIGNAL_RESET: u8 = 0x03;
    let enables = bus.read8(ENABLES) | 1 << 6;
    bus.write8(ENABLES, enables);
    bus.write8(ENABLES, enables | SIGNAL_RESET);
    bus.write8(ENABLES, enables & !SIGNAL_RESET);
    bus.write8(ENABLES, enables | SIGNAL_RESET);
    bus.write8(0x1f, 0x07);
    bus.pause(10);
    bus.write8(0xef, 0x07);
    bus.pause(10);

    const RECEIVE: u16 = 0x808;
    const RECEIVE_RESET: u32 = 1 << 28 | 1 << 29;
    bus.change32(RECEIVE, RECEIVE_RESET, 0);
    load(bus, settings, cut);
    let crystal = settings.crystal.into();
    bus.field(0x24, 0x7e00_0000, crystal);
    bus.field(0x28, 0x7e, crystal);
    bus.change32(0xa2c, 1 << 18 | 1 << 22, 0);
    bus.change32(RECEIVE, 0, RECEIVE_RESET);

    Radio {
        filter: [0xa24, 0xa28, 0xaac].map(|offset| bus.read32(offset)),
        gain: (bus.read32(GAIN) & GAIN_MASK) as u8,
        threshold: bus.read8(0xaaa) & 0x1f,
        level: 0,
        alarms: None,
    }
}

fn load(bus: &mut impl Bus, settings: &Settings, cut: u8) {
    let version = Version::new(settings, cut);
    version.apply(&tables::MAC, |offset, value| {
        bus.write8(offset as u16, value as u8);
    });
    version.apply(&tables::SIGNAL, |offset, value| {
        write_signal(bus, offset, value)
    });
    version.apply(&tables::GAIN, |offset, value| {
        write_signal(bus, offset, value)
    });
    if matches!(settings.variant, 2 | 4) {
        version.apply(&tables::SHARED_GAIN, |offset, value| {
            write_signal(bus, offset, value);
        });
    }
    version.apply(&tables::RADIO, |offset, value| match offset {
        0xffe => bus.pause(50_000),
        0xfe => bus.pause(100),
        _ => {
            write_component(bus, offset, value);
            bus.pause(1);
        }
    });
}

/// Una riga delle tabelle del segnale: un registro oppure un'attesa.
fn write_signal(bus: &mut impl Bus, offset: u32, value: u32) {
    match offset {
        0xfe => bus.pause(50_000),
        0xfd => bus.pause(5000),
        0xfc => bus.pause(1000),
        0xfb => bus.pause(50),
        0xfa => bus.pause(5),
        0xf9 => bus.pause(1),
        _ => bus.write32(offset as u16, value),
    }
}

/// Versione della scheda, come la indicano le condizioni delle tabelle.
#[derive(Clone, Copy, Debug)]
struct Version {
    variant: u32,
    package: u32,
    cut: u32,
}

impl Version {
    fn new(settings: &Settings, cut: u8) -> Self {
        // Nelle tabelle zero vuol dire «qualunque», quindi il valore zero diventa 15.
        let name = |value: u8| if value == 0 { 15 } else { value.into() };
        Self {
            variant: settings.variant.into(),
            package: name(settings.package),
            cut: name(cut),
        }
    }

    fn matches(self, condition: u32) -> bool {
        const PCI: u32 = 1;
        let is_met = |shift: u32, value: u32| {
            let wanted = condition >> shift & 0xf;
            wanted == 0 || wanted == value
        };
        is_met(24, self.cut)
            && is_met(12, self.package)
            && is_met(8, PCI)
            && condition & 0xff == self.variant
    }

    /// Consegna a `write` le coppie che valgono per questa versione.
    fn apply(self, table: &[[u32; 2]], mut write: impl FnMut(u32, u32)) {
        const CONDITION: u32 = 1 << 31;
        const CHECK: u32 = 1 << 30;
        let mut condition = 0;
        let (mut is_matched, mut is_skipped) = (true, false);
        for &[first, second] in table {
            if first & CONDITION != 0 {
                match first >> 28 & 3 {
                    // Fine.
                    3 => (is_matched, is_skipped) = (true, false),
                    // Altrimenti.
                    2 => is_matched = !is_skipped,
                    _ => condition = first,
                }
            } else if first & CHECK != 0 {
                is_matched = !is_skipped && self.matches(condition);
                is_skipped |= is_matched;
            } else if is_matched {
                write(first, second);
            }
        }
    }
}

const COMPONENT: u32 = 0xf_ffff;

fn write_component(bus: &mut impl Bus, offset: u32, value: u32) {
    let value = (offset & 0xff) << 20 | value & COMPONENT;
    bus.write32(0xc90, value & 0x0fff_ffff);
    bus.pause(13);
}

fn read_component(bus: &mut impl Bus, offset: u16) -> u32 {
    bus.read32(0x2800 + offset * 4) & COMPONENT
}

fn change_component(bus: &mut impl Bus, offset: u16, clear: u32, set: u32) {
    let value = read_component(bus, offset);
    write_component(bus, offset.into(), value & !clear | set);
}

/// Sintonizza la scheda su un canale di [`crate::CHANNELS`].
pub(crate) fn tune(bus: &mut impl Bus, radio: &Radio, settings: &Settings, channel: u8) {
    let is_high = channel >= FIRST_HIGH;
    const RECEIVE: u16 = 0x808;
    const FIRST_GENERATION: u32 = 1 << 28;
    const SCALE: u16 = 0xc1c;
    const CLOCK: u16 = 0x860;
    const CLOCK_MASK: u32 = 0x1ffe_0000;
    if is_high {
        bus.change32(0xa80, 0, 1 << 18);
        bus.change32(0x454, 0, 1 << 7);
        bus.change32(RECEIVE, FIRST_GENERATION, 0);
        bus.field(0x814, 0xfc00, 15);
        bus.field(SCALE, 0xf00, if channel <= 64 { 1 } else { 2 });
        let clock = match channel {
            ..=48 => 0x494,
            49..=64 => 0x453,
            65..=116 => 0x452,
            _ => 0x412,
        };
        bus.field(CLOCK, CLOCK_MASK, clock);
    } else {
        bus.change32(RECEIVE, 0, FIRST_GENERATION);
        bus.change32(0x454, 1 << 7, 0);
        bus.change32(0xa80, 1 << 18, 0);
        bus.field(0x814, 0xfc00, 15);
        bus.field(SCALE, 0xf00, 0);
        bus.field(CLOCK, CLOCK_MASK, 0x96a);
        bus.write32(0xa24, radio.filter[0]);
        bus.field(0xa28, 0xffff, radio.filter[1] & 0xffff);
        bus.write32(0xaac, radio.filter[2]);
    }
    // Canale largo 20 MHz.
    bus.change32(0x8ac, !0xffcf_fc00, 0x1001_0000);
    bus.change32(0x8c4, 0, 1 << 30);

    let swing = settings.swing[usize::from(is_high)];
    let scale = match swing {
        3..=5 => 0x16a,
        6..=8 => 0x101,
        9 => 0x0b6,
        _ => 0x200,
    };
    bus.field(SCALE, bits(21..=31), scale);

    bus.write8(0x483, 0);
    bus.change32(0x668, 1 << 7 | 1 << 8, 0);
    bus.change32(0x24, 1 << 20 | 1 << 21, 0);
    bus.write8(0x55c, 80);
    bus.write8(0x638, 80);
    bus.change8(0x454, 1 << 7, u8::from(is_high) << 7);

    tune_components(bus, settings, channel);

    bus.field(0x948, bits(28..=29), 2);
    bus.field(0x94c, bits(28..=29), 2);
    bus.change32(0xc20, 0, 1 << 31);
    bus.change32(0x8f0, 1 << 31, 0);
}

fn tune_components(bus: &mut impl Bus, settings: &Settings, channel: u8) {
    const CHANNEL: u16 = 0x18;
    const LOOPS: u16 = 0xdf;
    const CRYSTAL: u16 = 0xb8;
    let is_high = channel >= FIRST_HIGH;
    let mut value = read_component(bus, CHANNEL);
    value &= !(0x1_0300 | 0xff | 0x6_0000 | 0xc00);
    value |= u32::from(channel) | 0xc00;
    if is_high {
        value |= 0x1_0100;
    }
    if (100..=140).contains(&channel) {
        value |= 0x2_0000;
    }
    // Uscita verso l'antenna.
    let output = if is_high {
        Output::High
    } else if matches!(settings.variant, 2 | 4) {
        Output::Shared
    } else {
        Output::Low
    };
    select(bus, output);
    if is_high {
        change_component(bus, LOOPS, 1 << 6, 0);
    } else {
        change_component(bus, LOOPS, 0, 1 << 6);
        change_component(bus, 0x64, 0, 0xf);
    }
    write_component(bus, CHANNEL.into(), value);
    change_component(bus, CRYSTAL, 1 << 19, 0);
    change_component(bus, CRYSTAL, 0, 1 << 19);
}

/// Strada tra la radio e l'antenna.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    Low,
    /// A 2,4 GHz, insieme al Bluetooth.
    Shared,
    High,
}

fn select(bus: &mut impl Bus, output: Output) {
    const SHARED: u32 = 1 << 16;
    const OWN: u32 = 1 << 22 | 1 << 20;
    const LOW: u32 = 1 << 21;
    const HIGH: u32 = 1 << 23;
    const ALL: u32 = SHARED | OWN | LOW | HIGH | 1 << 18;
    bus.change32(0x1080, 0, 1 << 16);
    bus.change32(0x00, 0, 1 << 26);
    let state = bus.read32(0xcb8) & !ALL;
    if output != Output::High {
        let is_shared = output == Output::Shared;
        let (threshold, amplifier) = if is_shared {
            (0x0e, 0xfc84)
        } else {
            (0x12, 0x7532)
        };
        bus.field(0xa84, 0xff_0000, threshold);
        bus.field(0xa80, 0xffff, amplifier);
    }
    let chosen = match output {
        Output::Shared => SHARED,
        Output::Low => OWN | LOW,
        Output::High => OWN | HIGH,
    };
    bus.write32(0xcb8, state | chosen);
}

/// Imposta la potenza di ogni velocità per il canale scelto.
pub(crate) fn set_power(bus: &mut impl Bus, power: &Power, channel: u8) {
    for (offset, value) in (0x1d00..).step_by(4).zip(levels(power, channel)) {
        bus.write32(offset, u32::from_le_bytes(value));
    }
}

/// Potenze a 1-11, 6-18 e 24-54 Mb/s: quella misurata in fabbrica più una differenza, entro i limiti europei.
fn levels(power: &Power, channel: u8) -> [[u8; 4]; 3] {
    /// Differenze consigliate dal costruttore, rispetto all'ultima velocità della stessa generazione.
    const OLD: [i16; 4] = [6, 4, 2, 0];
    const NEW: [[i16; 4]; 2] = [[8, 8, 8, 8], [6, 4, 2, 0]];
    /// Limiti rispetto alle stesse velocità: prima generazione, poi le altre a 2,4 e a 5 GHz.
    const OLD_LIMIT: i16 = -2;
    const LOW_LIMIT: i16 = 2;
    const HIGH_LIMIT: i16 = 6;
    /// Il valore più alto che la scheda ammette.
    const MAX: i16 = 0x3f;

    let group = group(channel);
    let level = |base: i16, difference: i16| (base + difference).clamp(0, MAX) as u8;
    let (base, limit) = if channel >= FIRST_HIGH {
        let base = i16::from(power.high[group]) + i16::from(power.high_difference);
        (base, HIGH_LIMIT)
    } else {
        let base = i16::from(power.low[group]) + i16::from(power.low_difference);
        (base, LOW_LIMIT)
    };
    let new = NEW.map(|part| part.map(|difference| level(base, difference.min(limit))));
    let old = if channel >= FIRST_HIGH {
        // A 5 GHz la prima generazione non esiste.
        [0; 4]
    } else {
        OLD.map(|difference| level(power.old[group].into(), difference.min(OLD_LIMIT)))
    };
    [old, new[0], new[1]]
}

/// Gruppo di canali con la stessa potenza misurata.
fn group(channel: u8) -> usize {
    match channel {
        ..=2 | 36..=42 => 0,
        3..=5 | 44..=50 => 1,
        6..=8 | 52..=58 => 2,
        9..=11 | 60..=64 => 3,
        12..=14 | 100..=106 => 4,
        108..=114 => 5,
        116..=122 => 6,
        124..=130 => 7,
        132..=138 => 8,
        _ => 9,
    }
}

/// Attende la fine della calibrazione, eseguita dal programma della scheda.
pub(crate) fn finish_calibration(bus: &mut impl Bus) -> Result<(), Failure> {
    const RESULT: u16 = 0x08;
    const DONE: u32 = 0xa_bcde;
    let is_done = (0..300).any(|_| {
        let is_done = read_component(bus, RESULT) == DONE;
        if !is_done {
            bus.pause(2000);
        }
        is_done
    });
    write_component(bus, RESULT.into(), 0);
    if is_done {
        Ok(())
    } else {
        Err(Failure("la calibrazione della radio non finisce"))
    }
}

impl Radio {
    /// Da chiamare ogni due secondi: adatta la sensibilità ai disturbi contati nel frattempo. `signal` è la forza del
    /// punto di accesso, se c'è un collegamento.
    pub(crate) fn adapt(&mut self, bus: &mut impl Bus, signal: Option<i8>, is_high: bool) {
        let old: u32 = bus.read16(0xa5c).into();
        let new: u32 = bus.read16(0xf48).into();
        // Azzera i contatori.
        bus.change32(0x9a4, 0, 1 << 17);
        bus.change32(0x9a4, 1 << 17, 0);
        bus.change32(0xa2c, 1 << 15, 0);
        bus.change32(0xa2c, 0, 1 << 15);
        bus.change32(0xb58, 0, 1);
        bus.change32(0xb58, 1, 0);

        // Il segnale come lo intende la scheda: zero vale -100 dBm.
        let strength = signal.map(|signal| (i16::from(signal) + 100).clamp(0, 100) as u8);
        let alarms = if is_high { new } else { new + old };
        let gain = next_gain(self.gain, alarms, strength);
        if gain != self.gain {
            self.gain = gain;
            bus.field(GAIN, GAIN_MASK, gain.into());
        }
        if !is_high {
            let average = self.alarms.map_or(old, |alarms| (alarms * 3 + old) / 4);
            self.alarms = Some(average);
            if let Some(level) = next_level(gain, average, strength)
                && level != self.level
            {
                self.level = level;
                self.alarms = None;
                let limit = [3, 7, 13, 13, 13][usize::from(level)];
                bus.field(0xa08, 0x3f_0000, limit);
                bus.field(0xaa8, 0x1f_0000, u32::from(self.threshold + level * 2));
            }
        }
    }
}

/// Meno sensibilità quando i disturbi sembrano messaggi, ma senza perdere il punto di accesso.
fn next_gain(gain: u8, alarms: u32, strength: Option<u8>) -> u8 {
    /// Margine sopra il segnale più debole da ricevere.
    const MARGIN: u8 = 15;
    const LOWEST: u8 = 0x1c;
    let (limits, highest, middle) = match strength {
        Some(_) => ([750, 500, 250], 0x5a, 0x40),
        None => ([5000, 4000, 2000], 0x2a, 0x26),
    };
    let step = match alarms {
        alarms if alarms > limits[0] => 4,
        alarms if alarms > limits[1] => 3,
        alarms if alarms > limits[2] => 2,
        _ => 0,
    };
    let weakest = strength.unwrap_or(LOWEST).max(LOWEST);
    let highest = (weakest + MARGIN).min(highest);
    let lower = weakest.min(middle);
    let upper = (lower + MARGIN).min(highest);
    (gain.saturating_add(step).saturating_sub(2)).clamp(lower, upper)
}

/// Livello della soglia per la prima generazione. `None` lascia quello di prima.
fn next_level(gain: u8, alarms: u32, strength: Option<u8>) -> Option<u8> {
    if let Some(strength) = strength {
        if gain > 0x38 && strength > 32 {
            return Some(4);
        }
        if gain > 0x2a && strength > 32 {
            return Some(3);
        }
        if gain > 0x24 || strength > 24 {
            return Some(2);
        }
    }
    match alarms {
        1001.. => Some(1),
        ..500 => Some(0),
        _ => None,
    }
}
