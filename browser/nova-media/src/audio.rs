//! Dal suono del file a 48 kHz stereo.

use std::f32::consts::PI;

use symphonia::core::audio::Channels;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_OPUS, CODEC_ID_VORBIS};
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::packet::Packet;

use ruopus::MultistreamDecoder;

use crate::webm::{Codec, Track};
use crate::{Frame, RATE};

enum Kind {
    Opus {
        decoder: Box<ruopus::OpusDecoder>,
        channels: usize,
    },
    /// Più di due canali.
    Surround {
        decoder: MultistreamDecoder,
        layout: Layout,
    },
    Other(Box<dyn AudioDecoder>),
}

/// Come sono divisi i canali di Opus, quando sono più di due.
struct Layout {
    streams: usize,
    coupled: usize,
    /// Da dove viene ogni canale, nell'ordine di WAV.
    mapping: Vec<u8>,
}

impl Layout {
    /// Dall'intestazione di Opus: quella dei file Ogg e WebM, o quella dei file MP4.
    fn read(header: &[u8]) -> Option<Self> {
        let header = header.strip_prefix(b"OpusHead").unwrap_or(header);
        let count = usize::from(*header.get(1)?);
        // La famiglia 1 dice dove sta ogni canale. Le altre non hanno un posto preciso.
        if *header.get(10)? != 1 {
            return None;
        }
        let mapping = header.get(13..13 + count)?;
        // Opus li mette nell'ordine di Vorbis: sinistra, centro, destra…
        let order: &[usize] = match count {
            3 => &[0, 2, 1],
            4 => &[0, 1, 2, 3],
            5 => &[0, 2, 1, 3, 4],
            6 => &[0, 2, 1, 5, 3, 4],
            // Quello dietro al centro va in tutti e due.
            7 => &[0, 2, 1, 6, 3, 4, 5, 5],
            8 => &[0, 2, 1, 7, 3, 4, 5, 6],
            _ => return None,
        };
        Some(Self {
            streams: usize::from(*header.get(11)?),
            coupled: usize::from(*header.get(12)?),
            mapping: order.iter().map(|index| mapping[*index]).collect(),
        })
    }

    fn decoder(&self) -> Option<MultistreamDecoder> {
        MultistreamDecoder::try_with_rate(RATE, self.streams, self.coupled, &self.mapping).ok()
    }
}

pub(crate) struct Decoder {
    codec: Kind,
    rate: Option<Resampler>,
    samples: Vec<f32>,
}

impl Decoder {
    /// Assente se il formato non si conosce.
    pub(crate) fn new(parameters: &AudioCodecParameters) -> Option<Self> {
        let codec = if parameters.codec == CODEC_ID_OPUS {
            let channels = parameters
                .channels
                .as_ref()
                .map_or(2, |channels| channels.count());
            if channels > 2 {
                let layout = Layout::read(parameters.extra_data.as_deref()?)?;
                Kind::Surround {
                    decoder: layout.decoder()?,
                    layout,
                }
            } else {
                Kind::Opus {
                    decoder: Box::new(ruopus::OpusDecoder::try_with_rate(RATE, channels).ok()?),
                    channels,
                }
            }
        } else {
            let options = AudioDecoderOptions::default();
            Kind::Other(
                symphonia::default::get_codecs()
                    .make_audio_decoder(parameters, &options)
                    .ok()?,
            )
        };
        Some(Self {
            codec,
            rate: None,
            samples: Vec::new(),
        })
    }

    /// Per una traccia di WebM letta da `webm`.
    pub(crate) fn for_track(track: &Track) -> Option<Self> {
        let mut parameters = AudioCodecParameters::new();
        let extra = match track.codec {
            Codec::Opus => {
                parameters.for_codec(CODEC_ID_OPUS);
                track.private.clone()
            }
            Codec::Vorbis => {
                parameters.for_codec(CODEC_ID_VORBIS);
                vorbis_headers(&track.private)?
            }
            Codec::Vp9 => return None,
        };
        parameters
            .with_sample_rate(track.rate)
            .with_channels(Channels::Discrete(track.channels))
            .with_extra_data(extra.into());
        Self::new(&parameters)
    }

    /// Dopo un salto nel file.
    pub(crate) fn reset(&mut self) {
        match &mut self.codec {
            Kind::Opus { decoder, channels } => {
                if let Ok(new) = ruopus::OpusDecoder::try_with_rate(RATE, *channels) {
                    **decoder = new;
                }
            }
            Kind::Surround { decoder, layout } => {
                if let Some(new) = layout.decoder() {
                    *decoder = new;
                }
            }
            Kind::Other(decoder) => decoder.reset(),
        }
        self.rate = None;
    }

    /// Il suono di un pacchetto. Uno rovinato vale come silenzio, e gli altri si sentono.
    pub(crate) fn decode(&mut self, packet: &Packet) -> Vec<Frame> {
        let (channels, rate) = match &mut self.codec {
            Kind::Opus { decoder, channels } => {
                self.samples = decoder.decode_packet(&packet.data).unwrap_or_default();
                (*channels, RATE)
            }
            Kind::Surround { decoder, .. } => {
                self.samples = decoder.decode_packet(&packet.data).unwrap_or_default();
                (decoder.channels(), RATE)
            }
            Kind::Other(decoder) => {
                let audio = match decoder.decode(packet) {
                    Ok(audio) => audio,
                    Err(Error::ResetRequired) => {
                        decoder.reset();
                        return Vec::new();
                    }
                    Err(_) => return Vec::new(),
                };
                audio.copy_to_vec_interleaved(&mut self.samples);
                (audio.spec().channels().count(), audio.spec().rate())
            }
        };
        if channels == 0 || rate == 0 {
            return Vec::new();
        }
        let frames: Vec<Frame> = self.samples.chunks_exact(channels).map(mix).collect();
        if rate == RATE {
            return frames;
        }
        if self.rate.as_ref().is_none_or(|own| own.rate != rate) {
            self.rate = Some(Resampler::new(rate));
        }
        self.rate
            .as_mut()
            .map_or_else(Vec::new, |own| own.convert(&frames))
    }
}

/// Le due intestazioni che servono, tra le tre di Vorbis scritte in un file WebM.
fn vorbis_headers(private: &[u8]) -> Option<Vec<u8>> {
    let (&2, mut rest) = private.split_first()? else {
        return None;
    };
    // Le prime due lunghezze: tanti 255, e poi il resto.
    let mut lengths = [0; 2];
    for length in &mut lengths {
        loop {
            let (byte, after) = rest.split_first()?;
            rest = after;
            *length += usize::from(*byte);
            if *byte < 255 {
                break;
            }
        }
    }
    let (first, rest) = rest.split_at_checked(lengths[0])?;
    let setup = rest.get(lengths[1]..)?;
    Some([first, setup].concat())
}

/// Qualunque numero di canali in due. L'ordine è quello di WAV: sinistra, destra, centro, bassi, dietro.
fn mix(frame: &[f32]) -> Frame {
    const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let clean = |sample: f32| {
        if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };
    // Più canali insieme supererebbero il massimo, e il suono si sentirebbe rovinato.
    let both = |left: f32, right: f32| [clean(left * HALF), clean(right * HALF)];
    match *frame {
        [one] => [clean(one); 2],
        [left, right] => [clean(left), clean(right)],
        [left, right, center] => both(left + center * HALF, right + center * HALF),
        [left, right, back_left, back_right] => {
            both(left + back_left * HALF, right + back_right * HALF)
        }
        [left, right, center, back_left, back_right] => both(
            left + (center + back_left) * HALF,
            right + (center + back_right) * HALF,
        ),
        [left, right, center, _, ref back @ ..] => {
            let side = |start| back.iter().skip(start).step_by(2).sum::<f32>();
            both(
                left + (center + side(0)) * HALF,
                right + (center + side(1)) * HALF,
            )
        }
        [] => [0.0; 2],
    }
}

const TAPS: usize = 24;
const PHASES: usize = 512;

/// Cambia il numero di campioni al secondo, con un filtro che toglie ciò che non ci sta.
struct Resampler {
    rate: u32,
    kernels: Vec<[f32; TAPS]>,
    /// Gli ultimi campioni ricevuti, a cominciare da quello che serve al prossimo.
    past: Vec<Frame>,
    /// Posto del prossimo in `past`, in parti di campione.
    place: f64,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        let cut = (f64::from(RATE) / f64::from(rate)).min(1.0) as f32 * 0.95;
        let kernel = |phase: usize| {
            let shift = phase as f32 / PHASES as f32;
            let mut taps = [0.0; TAPS];
            for (index, tap) in taps.iter_mut().enumerate() {
                let x = index as f32 - (TAPS / 2 - 1) as f32 - shift;
                let sinc = if x.abs() < 1e-6 {
                    cut
                } else {
                    (PI * x * cut).sin() / (PI * x)
                };
                // Finestra di Blackman.
                let place = (x + (TAPS / 2) as f32) / TAPS as f32;
                let window =
                    0.42 - 0.5 * (2.0 * PI * place).cos() + 0.08 * (4.0 * PI * place).cos();
                *tap = sinc * window;
            }
            let sum: f32 = taps.iter().sum();
            taps.map(|tap| tap / sum)
        };
        Self {
            rate,
            kernels: (0..PHASES).map(kernel).collect(),
            past: vec![[0.0; 2]; TAPS / 2 - 1],
            place: 0.0,
        }
    }

    fn convert(&mut self, frames: &[Frame]) -> Vec<Frame> {
        self.past.extend_from_slice(frames);
        let step = f64::from(self.rate) / f64::from(RATE);
        let mut output = Vec::with_capacity((frames.len() as f64 / step) as usize + 1);
        loop {
            let start = self.place as usize;
            let Some(window) = self.past.get(start..start + TAPS) else {
                break;
            };
            let kernel =
                &self.kernels[((self.place.fract() * PHASES as f64) as usize).min(PHASES - 1)];
            let mut frame = [0.0; 2];
            for (sample, tap) in window.iter().zip(kernel) {
                frame[0] += sample[0] * tap;
                frame[1] += sample[1] * tap;
            }
            output.push(frame);
            self.place += step;
        }
        let used = (self.place as usize).min(self.past.len());
        self.past.drain(..used);
        self.place -= used as f64;
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_rate_keeps_the_sound() {
        let wave = |rate: u32| {
            move |index: usize| {
                let sample = (2.0 * PI * 997.0 * index as f32 / rate as f32).sin() * 0.5;
                [sample, -sample]
            }
        };
        for rate in [22_050, 32_000, 44_100, 96_000] {
            let input: Vec<_> = (0..rate as usize).map(wave(rate)).collect();
            let mut resampler = Resampler::new(rate);
            // A pezzi di lunghezza diversa, come arrivano.
            let output: Vec<_> = input
                .chunks(1111)
                .flat_map(|part| resampler.convert(part))
                .collect();
            assert!(
                output.len().abs_diff(RATE as usize) < 64,
                "{rate}: {}",
                output.len()
            );
            let error = (100..output.len() - 100)
                .map(|index| (output[index][0] - wave(RATE)(index)[0]).abs())
                .fold(0.0, f32::max);
            assert!(error < 0.01, "{rate}: {error}");
        }
    }

    #[test]
    fn every_channel_is_heard_and_nothing_is_too_loud() {
        for count in 1..=8 {
            for channel in (0..count).filter(|channel| count < 5 || *channel != 3) {
                let mut frame = vec![0.0; count];
                frame[channel] = 0.5;
                let [left, right] = mix(&frame);
                assert!(left > 0.2 || right > 0.2, "{channel} di {count}");
            }
            assert!(mix(&vec![1.0; count]).iter().all(|sample| *sample <= 1.0));
        }
        assert_eq!(mix(&[f32::NAN, f32::INFINITY]), [0.0, 0.0]);
    }
}
