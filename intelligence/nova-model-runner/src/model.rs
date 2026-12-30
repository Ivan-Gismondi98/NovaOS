//! Modelli della famiglia Qwen3 in formato GGUF, con i pesi sempre compressi.
//!
//! La versione di `candle-transformers` occupa oltre quattro volte la grandezza del file: espande l'intero vocabolario e
//! riserva subito la memoria per conversazioni lunghissime. Qui si espandono solo le righe usate, la conversazione occupa
//! solo ciò che le serve, e la domanda si legge un pezzo alla volta.

use std::io::{Read, Seek};

use candle::quantized::{GgmlDType, QMatMul, QTensor, gguf_file};
use candle::{Device, IndexOp, Module, Result, Tensor, bail};
use candle_nn::attention::cpu_flash::causal::causal_decode_f32_interleaved;
use candle_nn::attention::{AttnMask, flash_attn};
use candle_nn::kv_cache::RawInterleavedKvCache;
use candle_nn::{ops, rotary_emb};

/// Parole, o parti di parole, tra domanda e risposta.
pub const MAX_CONTEXT: usize = 1536;
/// Parti della domanda lette insieme. Con di più i calcoli intermedi occupano centinaia di MB, con meno si legge più
/// lentamente.
const READ_TOGETHER: usize = 128;
const CPU: Device = Device::Cpu;

struct Source<'a, R> {
    content: gguf_file::Content,
    reader: &'a mut R,
}

impl<R: Read + Seek> Source<'_, R> {
    fn tensor(&mut self, name: &str) -> Result<QTensor> {
        self.content.tensor(self.reader, name, &CPU)
    }

    fn matrix(&mut self, name: &str) -> Result<Matrix> {
        let weights = self.tensor(name)?;
        let one_row = weights.dtype() == GgmlDType::Q6K;
        Ok(Matrix {
            weights: QMatMul::from_qtensor(weights)?,
            one_row,
        })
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

struct Matrix {
    weights: QMatMul,
    /// Se la domanda va letta una parola alla volta: con più parole insieme Candle tiene anche una copia espansa di
    /// questi pesi, che dopo la domanda non serve più.
    one_row: bool,
}

impl Module for Matrix {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        let (_, length, _) = x.dims3()?;
        if !self.one_row || length == 1 {
            return self.weights.forward(x);
        }
        let rows = (0..length)
            .map(|index| {
                self.weights
                    .forward(&x.i((.., index..index + 1))?.contiguous()?)
            })
            .collect::<Result<Vec<_>>>()?;
        Tensor::cat(&rows, 1)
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
    query: Matrix,
    key: Matrix,
    value: Matrix,
    query_norm: Norm,
    key_norm: Norm,
    output: Matrix,
    before_network: Norm,
    gate: Matrix,
    up: Matrix,
    down: Matrix,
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

        let before = memory.len();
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
        } else {
            // Ogni parola guarda solo le precedenti, comprese quelle dei pezzi già letti.
            let (key, value) = if before == 0 {
                (key, value)
            } else {
                separate(memory, heads)?
            };
            let mask = AttnMask::causal_with_offset(before);
            flash_attn::<f32>(&query, &key, &value, scale, mask, None, None)?
                .transpose(1, 2)?
                .contiguous()?
        };
        self.output
            .forward(&found.reshape((1, length, heads.query * heads.size))?)
    }
}

/// Chiavi e valori di tutta la conversazione, che in memoria si alternano testa per testa.
fn separate(memory: &RawInterleavedKvCache, heads: Heads) -> Result<(Tensor, Tensor)> {
    let numbers = memory.data();
    let mut keys = Vec::with_capacity(numbers.len() / 2);
    let mut values = Vec::with_capacity(numbers.len() / 2);
    for pair in numbers.chunks_exact(2 * heads.size) {
        let (key, value) = pair.split_at(heads.size);
        keys.extend_from_slice(key);
        values.extend_from_slice(value);
    }
    let shape = (1, memory.len(), heads.key, heads.size);
    Ok((
        Tensor::from_vec(keys, shape, &CPU)?,
        Tensor::from_vec(values, shape, &CPU)?,
    ))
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
    output: Option<Matrix>,
    heads: Heads,
    position: Position,
}

/// Ciò che il modello ha già letto e scritto in una conversazione.
pub struct Conversation<'a> {
    model: &'a Model,
    memory: Vec<RawInterleavedKvCache>,
    length: usize,
    /// Quante parole ci stanno.
    room: usize,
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

    /// Comincia una conversazione di al massimo `room` parole, e mai più di [`MAX_CONTEXT`].
    pub fn begin(&self, room: usize) -> Conversation<'_> {
        let room = room.min(MAX_CONTEXT);
        let Heads { key, size, .. } = self.heads;
        Conversation {
            model: self,
            memory: (self.layers.iter())
                .map(|_| RawInterleavedKvCache::new(key, size, room))
                .collect(),
            length: 0,
            room,
        }
    }
}

impl Conversation<'_> {
    /// Quante parole si possono ancora leggere o scrivere.
    pub fn left(&self) -> usize {
        self.room - self.length
    }

    /// Legge altre parole e restituisce quanto ognuna del vocabolario è adatta a proseguire.
    pub fn read(&mut self, words: &[u32]) -> Result<Vec<f32>> {
        if words.is_empty() || words.len() > self.left() {
            bail!("testo vuoto o troppo lungo");
        }
        let model = self.model;
        let mut last = None;
        for part in words.chunks(READ_TOGETHER) {
            let x = self.advance(part)?;
            last = Some(x.i((.., part.len() - 1..))?.contiguous()?);
        }
        let Some(last) = last else {
            bail!("testo vuoto");
        };
        let last = model.norm.forward(&last)?;
        let scores = match &model.output {
            Some(output) => output.forward(&last)?,
            None => last.apply_op1_no_bwd(&model.words)?,
        };
        numbers(&scores)
    }

    fn advance(&mut self, words: &[u32]) -> Result<Tensor> {
        let model = self.model;
        let position = model.position.slice(self.length, words.len())?;
        let mut x = model
            .words
            .embedding(&Tensor::new(words, &CPU)?)?
            .unsqueeze(0)?;
        for (layer, memory) in model.layers.iter().zip(&mut self.memory) {
            x = layer.forward(&x, model.heads, &position, memory)?;
        }
        self.length += words.len();
        Ok(x)
    }
}
