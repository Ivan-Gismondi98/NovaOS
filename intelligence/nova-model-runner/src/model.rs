//! Modelli della famiglia Qwen3 in formato GGUF, con i pesi sempre compressi.
//!
//! La versione di `candle-transformers` occupa oltre quattro volte la grandezza del file: espande l'intero vocabolario e
//! riserva subito la memoria per conversazioni lunghissime. Qui si espandono solo le righe usate, e la memoria della
//! conversazione cresce con le parole.

use std::io::{Read, Seek};

use candle::quantized::{QMatMul, QTensor, gguf_file};
use candle::{Device, IndexOp, Module, Result, Tensor, bail};
use candle_nn::attention::cpu_flash::causal::causal_decode_f32_interleaved;
use candle_nn::attention::{AttnMask, flash_attn};
use candle_nn::kv_cache::RawInterleavedKvCache;
use candle_nn::{ops, rotary_emb};

/// Parole, o parti di parole, tra domanda e risposta.
pub const MAX_CONTEXT: usize = 1536;
/// Parti per cui si prepara la memoria all'inizio di ogni risposta. Oltre, raddoppia.
const FIRST_CONTEXT: usize = 256;
const CPU: Device = Device::Cpu;

struct Source<'a, R> {
    content: gguf_file::Content,
    reader: &'a mut R,
}

impl<R: Read + Seek> Source<'_, R> {
    fn tensor(&mut self, name: &str) -> Result<QTensor> {
        self.content.tensor(self.reader, name, &CPU)
    }

    fn matrix(&mut self, name: &str) -> Result<QMatMul> {
        QMatMul::from_qtensor(self.tensor(name)?)
    }

    fn norm(&mut self, name: &str, epsilon: f32) -> Result<Norm> {
        let weight = self.tensor(name)?.dequantize(&CPU)?;
        Ok(Norm { weight, epsilon })
    }

    fn value(&self, name: &str) -> Result<&gguf_file::Value> {
        match self.content.metadata.get(&format!("qwen3.{name}")) {
            Some(value) => Ok(value),
            None => bail!("manca «{name}»"),
        }
    }

    /// Un numero di elementi, mai zero né assurdo: da questi dipende la memoria richiesta.
    fn count(&self, name: &str, limit: usize) -> Result<usize> {
        let count = self.value(name)?.to_u32()? as usize;
        if !(1..=limit).contains(&count) {
            bail!("«{name}» non valido: {count}");
        }
        Ok(count)
    }
}

struct Norm {
    weight: Tensor,
    epsilon: f32,
}

impl Module for Norm {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        ops::rms_norm(x, &self.weight, self.epsilon)
    }
}

#[derive(Clone, Copy)]
struct Heads {
    /// Che cosa si cerca.
    query: usize,
    /// Dove si cerca: ognuna serve a più di quelle sopra.
    key: usize,
    /// Numeri di ognuna.
    size: usize,
}

struct Layer {
    before_attention: Norm,
    query: QMatMul,
    key: QMatMul,
    value: QMatMul,
    query_norm: Norm,
    key_norm: Norm,
    output: QMatMul,
    before_network: Norm,
    gate: QMatMul,
    up: QMatMul,
    down: QMatMul,
}

impl Layer {
    fn read<R: Read + Seek>(
        source: &mut Source<'_, R>,
        index: usize,
        epsilon: f32,
    ) -> Result<Self> {
        let name = |part: &str| format!("blk.{index}.{part}.weight");
        Ok(Self {
            before_attention: source.norm(&name("attn_norm"), epsilon)?,
            query: source.matrix(&name("attn_q"))?,
            key: source.matrix(&name("attn_k"))?,
            value: source.matrix(&name("attn_v"))?,
            query_norm: source.norm(&name("attn_q_norm"), epsilon)?,
            key_norm: source.norm(&name("attn_k_norm"), epsilon)?,
            output: source.matrix(&name("attn_output"))?,
            before_network: source.norm(&name("ffn_norm"), epsilon)?,
            gate: source.matrix(&name("ffn_gate"))?,
            up: source.matrix(&name("ffn_up"))?,
            down: source.matrix(&name("ffn_down"))?,
        })
    }

    fn forward(
        &self,
        x: &Tensor,
        heads: Heads,
        position: &Position,
        memory: &mut RawInterleavedKvCache,
    ) -> Result<Tensor> {
        let attention = self.attend(&self.before_attention.forward(x)?, heads, position, memory)?;
        let x = (x + attention)?;
        let inner = self.before_network.forward(&x)?;
        let gate = self.gate.forward(&inner)?.silu()?;
        let inner = (gate * self.up.forward(&inner)?)?;
        x + self.down.forward(&inner)?
    }

    fn attend(
        &self,
        x: &Tensor,
        heads: Heads,
        position: &Position,
        memory: &mut RawInterleavedKvCache,
    ) -> Result<Tensor> {
        let (_, length, _) = x.dims3()?;
        let split = |x: Tensor, count| x.reshape((1, length, count, heads.size));
        let query = self
            .query_norm
            .forward(&split(self.query.forward(x)?, heads.query)?)?;
        let key = self
            .key_norm
            .forward(&split(self.key.forward(x)?, heads.key)?)?;
        let value = split(self.value.forward(x)?, heads.key)?;
        let query = position.turn(&query)?;
        let key = position.turn(&key)?;

        let is_first = memory.is_empty();
        memory.write_kv_batch(&numbers(&key)?, &numbers(&value)?, length);
        let scale = 1.0 / (heads.size as f32).sqrt();
        let found = if length == 1 {
            causal_decode_f32_interleaved(
                &numbers(&query)?,
                memory.data(),
                heads.query,
                heads.key,
                heads.size,
                memory.len(),
                scale,
            )?
        } else if is_first {
            // Tutta la domanda insieme: ogni parola guarda solo le precedenti.
            let mask = AttnMask::causal_with_offset(0);
            flash_attn::<f32>(&query, &key, &value, scale, mask, None, None)?
                .transpose(1, 2)?
                .contiguous()?
        } else {
            bail!("dopo la domanda si procede una parola alla volta");
        };
        self.output
            .forward(&found.reshape((1, length, heads.query * heads.size))?)
    }
}

fn numbers(tensor: &Tensor) -> Result<Vec<f32>> {
    tensor.flatten_all()?.to_vec1()
}

/// Come ogni numero ruota secondo la posizione della parola.
struct Position {
    cosine: Tensor,
    sine: Tensor,
}

impl Position {
    fn new(size: usize, base: f32) -> Result<Self> {
        let frequencies: Vec<f32> = (0..size)
            .step_by(2)
            .map(|index| base.powf(-(index as f32) / size as f32))
            .collect();
        let frequencies = Tensor::from_vec(frequencies, (1, size / 2), &CPU)?;
        let positions: Vec<f32> = (0..MAX_CONTEXT).map(|index| index as f32).collect();
        let angles = Tensor::from_vec(positions, (MAX_CONTEXT, 1), &CPU)?.matmul(&frequencies)?;
        Ok(Self {
            cosine: angles.cos()?,
            sine: angles.sin()?,
        })
    }

    fn slice(&self, start: usize, length: usize) -> Result<Self> {
        Ok(Self {
            cosine: self.cosine.i(start..start + length)?,
            sine: self.sine.i(start..start + length)?,
        })
    }

    /// `x` ha una riga per parola, poi per testa.
    fn turn(&self, x: &Tensor) -> Result<Tensor> {
        let x = x.transpose(1, 2)?.contiguous()?;
        rotary_emb::rope(&x, &self.cosine, &self.sine)?
            .transpose(1, 2)?
            .contiguous()
    }
}

pub struct Model {
    words: QTensor,
    layers: Vec<Layer>,
    norm: Norm,
    /// Assente se per scegliere la parola si usa [`Self::words`].
    output: Option<QMatMul>,
    heads: Heads,
    position: Position,
}

/// Ciò che il modello ha già letto e scritto in una conversazione.
pub struct Conversation<'a> {
    model: &'a Model,
    memory: Vec<RawInterleavedKvCache>,
    length: usize,
}

impl Model {
    pub fn read<R: Read + Seek>(reader: &mut R) -> Result<Self> {
        let content = gguf_file::Content::read(reader)?;
        let family = content.metadata.get("general.architecture");
        if family.and_then(|family| family.to_string().ok().map(String::as_str)) != Some("qwen3") {
            bail!("famiglia di modelli sconosciuta");
        }
        let mut source = Source { content, reader };
        let heads = Heads {
            query: source.count("attention.head_count", 256)?,
            key: source.count("attention.head_count_kv", 256)?,
            size: source.count("attention.key_length", 1024)?,
        };
        if !heads.query.is_multiple_of(heads.key) || !heads.size.is_multiple_of(2) {
            bail!("misure del modello non valide");
        }
        let count = source.count("block_count", 256)?;
        let epsilon = source.value("attention.layer_norm_rms_epsilon")?.to_f32()?;
        let position = Position::new(heads.size, source.value("rope.freq_base")?.to_f32()?)?;
        let has_output = source.content.tensor_infos.contains_key("output.weight");
        Ok(Self {
            words: source.tensor("token_embd.weight")?,
            layers: (0..count)
                .map(|index| Layer::read(&mut source, index, epsilon))
                .collect::<Result<_>>()?,
            norm: source.norm("output_norm.weight", epsilon)?,
            output: has_output
                .then(|| source.matrix("output.weight"))
                .transpose()?,
            heads,
            position,
        })
    }

    pub fn begin(&self) -> Conversation<'_> {
        let Heads { key, size, .. } = self.heads;
        Conversation {
            model: self,
            memory: (self.layers.iter())
                .map(|_| RawInterleavedKvCache::new(key, size, FIRST_CONTEXT))
                .collect(),
            length: 0,
        }
    }
}

impl Conversation<'_> {
    /// Quante parole si possono ancora leggere o scrivere.
    pub fn left(&self) -> usize {
        MAX_CONTEXT - self.length
    }

    /// Legge altre parole e restituisce quanto ognuna del vocabolario è adatta a proseguire. Dopo la domanda si procede
    /// una parola alla volta.
    pub fn read(&mut self, words: &[u32]) -> Result<Vec<f32>> {
        let model = self.model;
        if words.is_empty() || words.len() > self.left() {
            bail!("testo vuoto o troppo lungo");
        }
        let position = model.position.slice(self.length, words.len())?;
        let mut x = model
            .words
            .embedding(&Tensor::new(words, &CPU)?)?
            .unsqueeze(0)?;
        for (layer, memory) in model.layers.iter().zip(&mut self.memory) {
            x = layer.forward(&x, model.heads, &position, memory)?;
        }
        self.length += words.len();
        let last = model
            .norm
            .forward(&x.i((.., words.len() - 1..))?.contiguous()?)?;
        let scores = match &model.output {
            Some(output) => output.forward(&last)?,
            None => last.apply_op1_no_bwd(&model.words)?,
        };
        numbers(&scores)
    }
}
