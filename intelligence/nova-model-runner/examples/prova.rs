//! Crea in una cartella il modello minuscolo delle prove: `prova <cartella>`.
//!
//! Ha la forma di uno vero, ma recita sempre la stessa frase: ogni parola indica la successiva, e gli altri calcoli
//! aggiungono solo un rumore troppo piccolo per cambiarla.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use candle::quantized::{GgmlDType, QTensor, gguf_file};
use candle::{Device, Tensor};
use gguf_file::Value;
use serde_json::json;

const SPECIAL: [&str; 4] = ["<|im_start|>", "<|im_end|>", "<think>", "</think>"];
/// La frase, che il servizio e gli scenari attendono. `Ġ` è lo spazio.
const PHRASE: [&str; 6] = ["Rispondo", "Ġda", "Ġquesto", "Ġcomputer", "Ġsenza", "Ġrete"];
const WIDTH: usize = 64;
const INNER: usize = 128;
const HEADS: usize = 4;
const LAYERS: usize = 2;

/// Numeri sempre uguali, che sembrano casuali.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 40) as f32 / (1_u64 << 23) as f32 - 1.0
    }

    fn matrix(
        &mut self,
        rows: usize,
        columns: usize,
        scale: f32,
    ) -> Result<QTensor, Box<dyn Error>> {
        let numbers = (0..rows * columns).map(|_| scale * self.next()).collect();
        matrix(numbers, rows, columns)
    }
}

fn matrix(numbers: Vec<f32>, rows: usize, columns: usize) -> Result<QTensor, Box<dyn Error>> {
    let tensor = Tensor::from_vec(numbers, (rows, columns), &Device::Cpu)?;
    Ok(QTensor::quantize(&tensor, GgmlDType::Q8_0)?)
}

fn ones(length: usize) -> Result<QTensor, Box<dyn Error>> {
    let tensor = Tensor::from_vec(vec![1_f32; length], length, &Device::Cpu)?;
    Ok(QTensor::quantize(&tensor, GgmlDType::F32)?)
}

/// Il segno con cui il formato scrive ogni byte.
fn letter(byte: u8) -> char {
    match byte {
        b'!'..=b'~' | 0xa1..=0xac | 0xae..=0xff => byte.into(),
        0..=b' ' => char::from_u32(0x100 + u32::from(byte)).unwrap_or_default(),
        0x7f..=0xa0 => char::from_u32(0x121 + u32::from(byte - 0x7f)).unwrap_or_default(),
        0xad => '\u{143}',
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    create(&PathBuf::from(folder))
}

/// Scrive modello e vocabolario in `folder`.
pub fn create(folder: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(folder)?;

    // Prima ogni byte, poi le parole della frase, poi i segni speciali.
    let letters = (0..=255).map(|byte| letter(byte).to_string());
    let words: Vec<String> = letters
        .chain(PHRASE.map(String::from))
        .chain(SPECIAL.map(String::from))
        .collect();
    let number = |word: &str| words.iter().position(|known| known == word);
    let (known, special) = words.split_at(words.len() - SPECIAL.len());
    let vocabulary: BTreeMap<&str, usize> = known
        .iter()
        .enumerate()
        .map(|(index, word)| (word.as_str(), index))
        .collect();
    let added: Vec<_> = (special.iter().zip(known.len()..))
        .map(|(word, id)| {
            json!({"id": id, "content": word, "single_word": false, "lstrip": false, "rstrip": false,
                   "normalized": false, "special": true})
        })
        .collect();
    let bytes = json!({"type": "ByteLevel", "add_prefix_space": false, "trim_offsets": false, "use_regex": false});
    let tokenizer = json!({
        "version": "1.0", "truncation": null, "padding": null, "added_tokens": added, "normalizer": null,
        "pre_tokenizer": bytes, "post_processor": null, "decoder": bytes,
        "model": {"type": "BPE", "dropout": null, "unk_token": null, "continuing_subword_prefix": "",
                  "end_of_word_suffix": "", "fuse_unk": false, "byte_fallback": false, "vocab": vocabulary,
                  "merges": []},
    });
    fs::write(folder.join("vocabolario.json"), tokenizer.to_string())?;

    let mut noise = Noise(1);
    let rows: Vec<Vec<f32>> = (words.iter())
        .map(|_| (0..WIDTH).map(|_| noise.next().signum()).collect())
        .collect();
    // Prima della risposta c'è sempre una riga vuota.
    let chain = ["Ċ"].into_iter().chain(PHRASE).chain(["<|im_end|>"]);
    let chain: Vec<usize> = chain
        .map(number)
        .collect::<Option<_>>()
        .ok_or("parola assente")?;
    let mut output = vec![vec![0.0; WIDTH]; words.len()];
    for pair in chain.windows(2) {
        output[pair[1]].clone_from(&rows[pair[0]]);
    }

    let mut tensors = vec![
        (
            "token_embd.weight".to_owned(),
            matrix(rows.concat(), words.len(), WIDTH)?,
        ),
        (
            "output.weight".to_owned(),
            matrix(output.concat(), words.len(), WIDTH)?,
        ),
        ("output_norm.weight".to_owned(), ones(WIDTH)?),
    ];
    for layer in 0..LAYERS {
        for (name, rows, columns) in [
            ("attn_q", WIDTH, WIDTH),
            ("attn_k", WIDTH / 2, WIDTH),
            ("attn_v", WIDTH / 2, WIDTH),
            ("attn_output", WIDTH, WIDTH),
            ("ffn_gate", INNER, WIDTH),
            ("ffn_up", INNER, WIDTH),
            ("ffn_down", WIDTH, INNER),
        ] {
            tensors.push((
                format!("blk.{layer}.{name}.weight"),
                noise.matrix(rows, columns, 0.02)?,
            ));
        }
        for (name, length) in [
            ("attn_norm", WIDTH),
            ("ffn_norm", WIDTH),
            ("attn_q_norm", WIDTH / HEADS),
            ("attn_k_norm", WIDTH / HEADS),
        ] {
            tensors.push((format!("blk.{layer}.{name}.weight"), ones(length)?));
        }
    }
    let facts = [
        ("general.architecture", Value::String("qwen3".into())),
        ("qwen3.block_count", Value::U32(LAYERS as u32)),
        ("qwen3.attention.head_count", Value::U32(HEADS as u32)),
        (
            "qwen3.attention.head_count_kv",
            Value::U32(HEADS as u32 / 2),
        ),
        (
            "qwen3.attention.key_length",
            Value::U32((WIDTH / HEADS) as u32),
        ),
        ("qwen3.attention.layer_norm_rms_epsilon", Value::F32(1e-6)),
        ("qwen3.rope.freq_base", Value::F32(1_000_000.0)),
    ];
    let facts: Vec<_> = facts.iter().map(|(name, value)| (*name, value)).collect();
    let tensors: Vec<_> = tensors
        .iter()
        .map(|(name, tensor)| (name.as_str(), tensor))
        .collect();
    gguf_file::write(
        &mut File::create(folder.join("modello.gguf"))?,
        &facts,
        &tensors,
    )?;
    Ok(())
}
