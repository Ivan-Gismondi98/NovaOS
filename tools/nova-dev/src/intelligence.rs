//! Programmi e modelli dell'intelligenza artificiale locale.
//!
//! Un modello vero occupa più di un GB e non sta nel repository: versione e impronte sono fissate qui, e ognuno lo scarica
//! dal sito di chi lo pubblica. Le prove ne usano uno minuscolo, creato da `intelligence/nova-model-runner`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::architecture::Architecture;
use crate::std_library::{self, MODEL_RUNNER_DIRECTORY, NATURAL_VOICE_PROCESSOR};
use crate::{Error, cargo, image, limine, package, progress, volume};

/// Nel volume del sistema. La conosce anche `intelligence/nova-intelligence/src/system.rs`.
const FOLDER: &str = "programmi/intelligenza";

const NAME: &str = "qwen3";
/// La stessa licenza del modello di partenza.
const WEIGHTS: Remote = Remote {
    url: "https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/d7f544eead698dbd1f15126ef60b45a1e1933222/\
          Qwen3-1.7B-Q4_K_M.gguf",
    name: nova_package::MODEL,
    sha256: "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897",
};
const VOCABULARY: Remote = Remote {
    url: "https://huggingface.co/Qwen/Qwen3-1.7B/resolve/70d244cc86ccca08cf5af4e1e306ecf908b1ad5e/tokenizer.json",
    name: nova_package::VOCABULARY,
    sha256: "aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4",
};
const LICENSE: Remote = Remote {
    url: "https://huggingface.co/Qwen/Qwen3-1.7B/resolve/70d244cc86ccca08cf5af4e1e306ecf908b1ad5e/LICENSE",
    name: nova_package::MODEL_LICENSE,
    sha256: "832dd9e00a68dd83b3c3fb9f5588dad7dcf337a0db50f7d9483f310cd292e92e",
};

struct Remote {
    url: &'static str,
    name: &'static str,
    sha256: &'static str,
}

impl Remote {
    fn download(&self, folder: &Path) -> Result<(), Error> {
        let file = folder.join(self.name);
        if file.is_file() && limine::sha256(&file)? == self.sha256 {
            return Ok(());
        }
        eprintln!("Scarico il modello linguistico: {}", self.name);
        limine::download(self.url, &file)?;
        limine::verify(&file, self.sha256)
    }
}

fn manifest(name: &str, title: &str, publisher: &str, description: &str) -> String {
    format!(
        "identificativo = {name}\nnome = {title}\nversione = 1.0.0\neditore = {publisher}\n\
         descrizione = {description}\ntipo = modello\n"
    )
}

fn real_manifest() -> String {
    manifest(
        NAME,
        "Qwen3 1.7B",
        "Alibaba Cloud",
        "Risponde a domande semplici in italiano. Usa circa 2,5 GB di memoria mentre lavora",
    )
}

/// Aggiunge al contenuto del volume il servizio e il programma che esegue i modelli.
///
/// Il secondo esiste solo per x86-64. Altrove il servizio risponde che non può.
pub(crate) fn add(content: &Path, service: &Path, architecture: Architecture) -> Result<(), Error> {
    let folder = content.join(FOLDER);
    fs::create_dir_all(&folder)?;
    fs::copy(service, folder.join("servizio"))?;
    if architecture == Architecture::X86_64 {
        fs::copy(std_library::model_runner()?, folder.join("modello"))?;
    }
    Ok(())
}

/// Installa i due modelli delle prove. Li conosce anche `graphics/nova-desktop-test`, `examples/scrivania/services.rs`.
pub(crate) fn install_trial(content: &Path) -> Result<(), Error> {
    let folder = content.join("programmi/applicazioni/prova");
    let root = progress::root();
    image::execute(
        cargo::command()
            .args([
                "run",
                "--release",
                "--locked",
                "--quiet",
                "--example",
                "prova",
            ])
            .arg("--manifest-path")
            .arg(root.join(MODEL_RUNNER_DIRECTORY).join("Cargo.toml"))
            .arg("--target-dir")
            .arg(root.join("target/nova/modello-esempi"))
            .env("RUSTFLAGS", NATURAL_VOICE_PROCESSOR)
            .arg("--")
            .arg(&folder),
    )?;
    fs::write(folder.join(nova_package::MODEL_LICENSE), "Prova\n")?;
    let text = manifest(
        "prova",
        "Modello di prova",
        "Prova",
        "Dice sempre la stessa frase",
    );
    fs::write(folder.join(nova_app_manifest::FILE), text)?;
    package::seal(&folder, &volume::system_key())?;

    // Firmato ma illeggibile: il programma lo rifiuta.
    let broken = content.join("programmi/applicazioni/rovinato");
    fs::create_dir_all(&broken)?;
    for name in [nova_package::VOCABULARY, nova_package::MODEL_LICENSE] {
        fs::copy(folder.join(name), broken.join(name))?;
    }
    fs::write(broken.join(nova_package::MODEL), "GGUF, ma rovinato")?;
    let text = manifest("rovinato", "Modello rovinato", "Prova", "Non funziona");
    fs::write(broken.join(nova_app_manifest::FILE), text)?;
    package::seal(&broken, &volume::system_key())
}

fn output() -> PathBuf {
    progress::root().join("target/nova/modelli")
}

/// Scarica il modello vero e ne prepara il pacchetto, con la chiave di prova: è per questo computer.
pub(crate) fn create() -> Result<(), Error> {
    let folder = output().join(NAME);
    fs::create_dir_all(&folder)?;
    for remote in [WEIGHTS, VOCABULARY, LICENSE] {
        remote.download(&folder)?;
    }
    fs::write(folder.join(nova_app_manifest::FILE), real_manifest())?;
    let target = output().join(format!("{NAME}.nova"));
    package::write(&folder, &volume::system_key(), &target)?;
    println!("{}: {} byte", target.display(), target.metadata()?.len());
    println!(
        "È firmato con la chiave di prova: si installa da RustyStore, con cargo nova desktop."
    );
    Ok(())
}

/// Il pacchetto, se [`create`] l'ha preparato.
pub(crate) fn package() -> Option<PathBuf> {
    let path = output().join(format!("{NAME}.nova"));
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use nova_app_manifest::{Kind, Manifest};

    use super::*;

    #[test]
    fn manifest_is_valid() {
        let manifest = Manifest::parse(&real_manifest()).unwrap();
        assert_eq!((manifest.name.as_str(), manifest.kind), (NAME, Kind::Model));
    }
}
