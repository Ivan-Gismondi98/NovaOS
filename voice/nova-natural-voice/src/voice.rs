//! Pocket TTS di Kyutai con la voce «Giovanni»: dal testo ai campioni, un fotogramma per volta.
//!
//! Il modello è uno solo per tutto l'italiano. La voce è lo stato in cui si trova dopo aver ascoltato il parlante: ogni
//! frase parte da una copia di quello stato.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::ops::ControlFlow;
use std::path::Path;

use nova_voice_protocol::RATE;
use ptts::Tokenizer;
use ptts::flow_lm::{FlowLMState, NormalRng, StepInput};
use ptts::tok::Tok;
use ptts::transformer::{LayerAttentionState, StreamingMHAState, StreamingTransformerState};
use ptts::tts_model::{TTSConfig, TTSModel, TTSState};
use xn::nn::VB;
use xn::nn::var_builder::Path as Weights;
use xn::quantized::Q80F32;
use xn::{CPU, CpuDevice, Error, Result, Tensor};

use crate::text;

/// Pesi del modello e stato della voce, preparati da `examples/prepara.rs`.
pub const MODEL: &str = "modello.gguf";
pub const TOKENIZER: &str = "tokenizer.json";

const CONFIG: &str = include_str!("config.json");
/// Fotogrammi in un secondo, ciascuno di 80 ms.
const FRAMES: f32 = 12.5;
/// Quanto cambia il tono da una frase all'altra, come in `italian.yaml`.
const TEMPERATURE: f32 = 0.3;
/// La stessa frase si dice sempre nello stesso modo.
const SEED: u64 = 42;
/// Prima di questo fotogramma il segnale di fine non vale: alcune parole brevi verrebbero tagliate.
const FIRST_END: usize = 6;
/// Il decodificatore parte con un piccolo scatto: i primi 5 ms salgono da zero.
const FADE: usize = RATE / 200;

pub struct Voice {
    model: TTSModel<Q80F32>,
    tokenizer: Tok,
    state: StreamingTransformerState<f32, CpuDevice>,
    /// Posizioni occupate dalla voce.
    used: usize,
}

impl Voice {
    pub fn open(folder: &Path) -> Result<Self> {
        let config: TTSConfig = serde_json::from_str(CONFIG).map_err(Error::wrap)?;
        let json = fs::read(folder.join(TOKENIZER)).map_err(Error::wrap)?;
        let file = File::open(folder.join(MODEL)).map_err(Error::wrap)?;
        let weights = VB::load_gguf(BufReader::new(file), CPU)?.root();
        let own = Box::new(Tok::from_bytes(&json)?);
        let model = TTSModel::load(&weights, own, &config, &HashMap::new())?;
        let (state, used) = speaker(&weights.pp("voce"), &config)?;
        Ok(Self {
            model,
            tokenizer: Tok::from_bytes(&json)?,
            state,
            used,
        })
    }

    /// Prepara un testo e passa i campioni a `emit` man mano che sono pronti. Si ferma se `emit` lo chiede.
    pub fn say(
        &self,
        text: &str,
        mut emit: impl FnMut(&[f32]) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        let length = |part: &str| {
            self.tokenizer
                .encode(part)
                .map_or(usize::MAX, |ids| ids.len())
        };
        for part in text::parts(text, length) {
            if self.say_part(&part, &mut emit)?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    fn say_part(
        &self,
        text: &str,
        emit: &mut impl FnMut(&[f32]) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>> {
        let tokens = self.tokenizer.encode(text)?;
        // Un token ogni tre decimi di secondo, più due secondi: oltre, la voce si è persa.
        let limit = ((tokens.len() as f32 / 3.0 + 2.0) * FRAMES).ceil() as usize;
        let room = self.used + tokens.len() + limit;
        let mut state = TTSState {
            flow_lm_state: FlowLMState::new(self.state.with_seq_budget(room)?, None),
        };
        let mut decoder = self.model.init_mimi_state(1)?;
        let mut noise = NormalRng::new(TEMPERATURE, SEED)?;
        let tail = if text.split(' ').count() <= 4 { 5 } else { 3 };

        self.model.prompt_text_and_bos(&mut state, &tokens)?;
        let mut previous: Option<Tensor<f32, CpuDevice>> = None;
        let mut end = None;
        for frame in 0..limit {
            let input = match &previous {
                None => StepInput::Bos { batch: 1 },
                Some(latent) => StepInput::Latent(latent),
            };
            let (latent, last) = self.model.generate_step(&mut state, input, &mut noise)?;
            if last && end.is_none() && frame >= FIRST_END {
                end = Some(frame + tail);
            }
            if end.is_some_and(|end| frame >= end) {
                break;
            }
            let mut samples = self.model.decode_latent(&latent, &mut decoder)?.to_vec()?;
            if frame == 0 {
                for (position, sample) in samples.iter_mut().take(FADE).enumerate() {
                    *sample *= position as f32 / FADE as f32;
                }
            }
            if emit(&samples).is_break() {
                return Ok(ControlFlow::Break(()));
            }
            previous = Some(latent);
        }
        Ok(ControlFlow::Continue(()))
    }
}

/// Stato del modello dopo aver ascoltato la voce.
fn speaker(
    weights: &Weights<CpuDevice>,
    config: &TTSConfig,
) -> Result<(StreamingTransformerState<f32, CpuDevice>, usize)> {
    let heads = config.flow_lm.num_heads;
    let size = config.flow_lm.d_model / heads;
    let mut used = 0;
    let mut layer_states = Vec::with_capacity(config.flow_lm.num_layers);
    for layer in 0..config.flow_lm.num_layers {
        let weights = weights.pp(layer);
        used = match weights.shape("chiavi").map(|shape| shape.dims()) {
            Some(&[1, used, ..]) => used,
            _ => xn::bail!("manca la voce nel livello {layer}"),
        };
        let shape = (1, used, heads, size);
        layer_states.push(LayerAttentionState::FlowLm(StreamingMHAState {
            k_cache: weights.tensor("chiavi", shape)?,
            v_cache: weights.tensor("valori", shape)?,
            current_end: used,
            ring: None,
        }));
    }
    Ok((StreamingTransformerState { layer_states }, used))
}
