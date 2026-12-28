//! Prepara i dati della voce dai file pubblicati da Kyutai: `prepara <modello> <voce> <cartella>`.
//!
//! I pesi dei sei livelli principali diventano interi a 8 bit. La parte che serve a imitare una voce nuova viene tolta:
//! il sistema può parlare solo con la voce inclusa.

use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;

use nova_natural_voice::MODEL;
use ptts::loader;
use xn::quantized::{GgmlDType, QTensor, gguf_file};
use xn::{CPU, CpuDevice, Shape, TypedTensor, safetensors};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Segno che precede la voce: `ptts` lo cerca con un altro nome.
const BEFORE_VOICE: &str = "flow_lm.bos_before_voice";
const SINK: &str = "flow_lm.condition_provider.conditioners.speaker_wavs.sink";
const REDUCED: [&str; 4] = [
    "linear1.weight",
    "linear2.weight",
    "self_attn.in_proj.weight",
    "self_attn.out_proj.weight",
];

fn main() -> Result<()> {
    let paths: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [model, voice, folder] = paths.as_slice() else {
        return Err("servono modello, voce e cartella".into());
    };
    let mut tensors = Vec::new();
    for (name, tensor) in safetensors::load_from_file(model, &CPU)? {
        let Some(name) = loader::remap_key(&name) else {
            continue;
        };
        if loader::is_unused_by_tts_model(&name) && !name.starts_with("mimi.quantizer.output_proj")
        {
            continue;
        }
        let reduced = name.starts_with("flow_lm.transformer.layers.")
            && REDUCED.iter().any(|end| name.ends_with(end));
        let kind = if reduced {
            GgmlDType::Q8_0
        } else {
            GgmlDType::BF16
        };
        let data = QTensor::quantize_f32(&floats(&tensor)?, tensor.shape(), kind)?;
        let name = if name == BEFORE_VOICE {
            SINK.to_owned()
        } else {
            name
        };
        tensors.push((name, data));
    }
    add_voice(&mut tensors, &safetensors::load_from_file(voice, &CPU)?)?;
    // Sempre nello stesso ordine: gli stessi file danno gli stessi byte.
    tensors.sort_by(|(first, _), (second, _)| first.cmp(second));

    let list: Vec<_> = tensors
        .iter()
        .map(|(name, data)| (name.as_str(), data))
        .collect();
    let mut file = BufWriter::new(File::create(folder.join(MODEL))?);
    gguf_file::write(&mut file, &[], &list)?;
    file.into_inner()?.sync_all()?;
    Ok(())
}

/// Ogni livello ha chiavi e valori in un solo blocco: si separano, senza le posizioni vuote in fondo.
fn add_voice(
    tensors: &mut Vec<(String, QTensor)>,
    voice: &HashMap<String, TypedTensor<CpuDevice>>,
) -> Result<()> {
    for layer in 0.. {
        let source = format!("transformer.layers.{layer}.self_attn");
        let Some(cache) = voice.get(&format!("{source}/cache")) else {
            return if layer == 0 {
                Err("il file non contiene una voce".into())
            } else {
                Ok(())
            };
        };
        let [2, 1, room, heads, size] = *cache.shape().dims() else {
            return Err("forma della voce non prevista".into());
        };
        let Some(TypedTensor::I64(offset)) = voice.get(&format!("{source}/offset")) else {
            return Err("manca la lunghezza della voce".into());
        };
        let used = offset.to_vec()?.first().copied().unwrap_or(0) as usize;
        if used == 0 || used > room {
            return Err("lunghezza della voce non valida".into());
        }
        let data = floats(cache)?;
        let shape = Shape::from((1, used, heads, size));
        let (keys, values) = data.split_at(room * heads * size);
        for (name, data) in [("chiavi", keys), ("valori", values)] {
            let data = &data[..used * heads * size];
            let data = QTensor::quantize_f32(data, &shape, GgmlDType::F32)?;
            tensors.push((format!("voce.{layer}.{name}"), data));
        }
    }
    Ok(())
}

fn floats(tensor: &TypedTensor<CpuDevice>) -> Result<Vec<f32>> {
    Ok(match tensor {
        TypedTensor::F32(tensor) => tensor.to_vec()?,
        TypedTensor::BF16(tensor) => tensor
            .to_vec()?
            .iter()
            .map(|value| value.to_f32())
            .collect(),
        _ => return Err("tipo di dati non previsto".into()),
    })
}
