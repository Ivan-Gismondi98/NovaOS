//! Scarica, verifica e prepara la voce naturale del lettore dello schermo.
//!
//! Il modello di Kyutai non sta nel repository: GitHub non accetta file così grandi. Versione e impronte sono fissate
//! qui; per aggiornarle vedere docs/decisions/0275-voce-naturale.md.

use std::fs;
use std::path::{Path, PathBuf};

use crate::std_library::{self, NATURAL_VOICE_DIRECTORY, NATURAL_VOICE_PROCESSOR};
use crate::{Error, cargo, image, limine, progress};

const SOURCE: &str = "https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/resolve/\
                      0fc18535ef60b43603130f82832a2b6dbbe6b04b/languages/italian";
const WEIGHTS: Remote = Remote {
    path: "model.safetensors",
    sha256: "16365c43eaabee9b222cd414d6a48f0976b4800a21fe5d55253f645eff7eeb1f",
};
const SPEAKER: Remote = Remote {
    path: "embeddings/giovanni.safetensors",
    sha256: "5cede7852c7076f611750e4a8d3c95d19c6386852abc55940b3279f775fc5f9b",
};
const TOKENIZER: Remote = Remote {
    path: "tokenizer.json",
    sha256: "4bc1c0d4d54f9480183e94c94cfabf74fd89b0912537d4ef607d1982c4a381ec",
};
/// I pesi e la voce insieme, come li prepara `voice/nova-natural-voice/examples/prepara.rs`.
const MODEL: &str = "modello.gguf";
const MODEL_SHA256: &str = "d6b726fe58f3872c15936fec0da9cf7e0c001197bf075cbf8a77ca26a1747785";

/// Nel volume del sistema. La conosce anche `voice/nova-voice/src/launch.rs`.
const FOLDER: &str = "voce/giovanni";
/// Spazio da aggiungere al disco di una macchina virtuale.
pub(crate) const SPACE: u64 = 200 << 20;

struct Remote {
    path: &'static str,
    sha256: &'static str,
}

/// Aggiunge la voce al contenuto del volume. `limits` cambia quando il lettore la usa: vedere `Limits::parse` in
/// `voice/nova-voice/src/natural.rs`.
pub(crate) fn add(content: &Path, limits: Option<&str>) -> Result<(), Error> {
    let folder = content.join(FOLDER);
    fs::create_dir_all(&folder)?;
    let data = prepare()?;
    for name in [MODEL, TOKENIZER.path] {
        fs::copy(data.join(name), folder.join(name))?;
    }
    let root = progress::root();
    fs::copy(
        root.join(NATURAL_VOICE_DIRECTORY).join("ATTRIBUZIONE.txt"),
        folder.join("attribuzione.txt"),
    )?;
    fs::copy(std_library::natural_voice()?, folder.join("programma"))?;
    if let Some(limits) = limits {
        fs::write(folder.join("limiti.txt"), limits)?;
    }
    Ok(())
}

/// Prepara tutto in anticipo, per gli scenari che partono insieme.
pub(crate) fn build() -> Result<(), Error> {
    prepare()?;
    std_library::natural_voice().map(drop)
}

/// Cartella con i dati pronti. Li scarica e li prepara solo se mancano o sono alterati.
fn prepare() -> Result<PathBuf, Error> {
    let folder = progress::root().join("target/nova/giovanni");
    fs::create_dir_all(&folder)?;
    TOKENIZER.download(&folder)?;
    let model = folder.join(MODEL);
    if model.is_file() && limine::sha256(&model)? == MODEL_SHA256 {
        return Ok(folder);
    }
    let weights = WEIGHTS.download(&folder)?;
    let speaker = SPEAKER.download(&folder)?;
    run_example("prepara", &[&weights, &speaker, &folder])?;
    limine::verify(&model, MODEL_SHA256)?;
    // Non servono più: insieme occupano più del doppio del risultato.
    fs::remove_file(weights)?;
    fs::remove_file(speaker)?;
    Ok(folder)
}

/// Dice una frase su questo computer e scrive i campioni in `output`, come un file WAV.
pub(crate) fn say(phrase: &str, output: &Path) -> Result<(), Error> {
    run_example("frase", &[&prepare()?, Path::new(phrase), output])
}

fn run_example(name: &str, arguments: &[&Path]) -> Result<(), Error> {
    let root = progress::root();
    image::execute(
        cargo::command()
            .args(["run", "--release", "--locked", "--quiet", "--example", name])
            .arg("--manifest-path")
            .arg(root.join(NATURAL_VOICE_DIRECTORY).join("Cargo.toml"))
            .arg("--target-dir")
            .arg(root.join("target/nova/voce-naturale-esempi"))
            // Come il programma, altrimenti i calcoli non danno gli stessi numeri.
            .env("RUSTFLAGS", NATURAL_VOICE_PROCESSOR)
            .arg("--")
            .args(arguments),
    )
}

impl Remote {
    fn download(&self, folder: &Path) -> Result<PathBuf, Error> {
        let name = self.path.rsplit('/').next().unwrap_or(self.path);
        let file = folder.join(name);
        if file.is_file() && limine::sha256(&file)? == self.sha256 {
            return Ok(file);
        }
        eprintln!("Scarico la voce naturale: {name}");
        limine::download(&format!("{SOURCE}/{}", self.path), &file)?;
        limine::verify(&file, self.sha256)?;
        Ok(file)
    }
}
