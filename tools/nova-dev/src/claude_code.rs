//! Pacchetto di Claude Code: il programma ufficiale di Anthropic, non modificato, con i comandi di Ubuntu che usa per
//! lavorare. Non è software libero: ognuno lo scarica dal sito di chi lo pubblica, e il pacchetto resta sul suo computer.
//!
//! Versione e impronta sono fissate qui. Le prove sono in docs/apps/claude-code.md.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, crafts, image, linux, package, progress, volume};

pub(crate) const NAME: &str = "claude-code";
pub(crate) const VERSION: &str = "2.1.358";
const SOURCE: &str = "https://registry.npmjs.org/@anthropic-ai/claude-code-linux-x64/-";
const SHA256: &str = "2da49c7c61ec87f27789f9f2e0cbd40b39a1dffa156f10df74c3e674cd83368a";
/// Con questo git scarica e invia con HTTPS.
const GIT: &str = "/usr/lib/git-core/git-remote-https";
const AUTHORITIES: &str = "/etc/ssl/certs/ca-certificates.crt";
/// Spazio da aggiungere al disco di una macchina virtuale.
pub(crate) const SPACE: u64 = 700 << 20;
/// Le nuove versioni arrivano con il pacchetto, che il programma non può modificare.
const PROGRAM: &str = "#!/usr/bin/bash\n\
    export SHELL=/usr/bin/bash DISABLE_AUTOUPDATER=1\n\
    cd /documenti 2>/dev/null || cd\n\
    exec claude \"$@\"\n";

fn manifest() -> String {
    format!(
        "identificativo = {NAME}\nnome = Claude Code\nversione = {VERSION}\neditore = Anthropic\n\
         descrizione = Scrive e corregge programmi insieme a te, dal terminale\n\
         ambiente = linux\nterminale = sì\nmemoria = 2048\n\
         permesso = rete: Parlare con Claude, che riceve ciò che scrivi e i file che servono\n\
         permesso = documenti: Leggere i tuoi file\n\
         permesso = modifica-documenti: Modificare i tuoi file\n"
    )
}

fn output() -> PathBuf {
    progress::root().join("target/nova/claude-code")
}

/// Cartella dell'applicazione installata, preparata da [`create`].
pub(crate) fn folder() -> Result<PathBuf, Error> {
    let folder = output().join(NAME);
    if folder.join(nova_app_manifest::SEAL).exists() {
        return Ok(folder);
    }
    Err("Claude Code non è pronto: cargo nova claude-code".into())
}

/// Il pacchetto si firma sempre con la chiave di prova: non si può pubblicare.
pub(crate) fn create() -> Result<(), Error> {
    let output = output();
    let title = format!("claude-code-linux-x64-{VERSION}.tgz");
    let original = output.join("originale");
    crafts::unpack(
        &format!("{SOURCE}/{title}"),
        &output.join(title),
        SHA256,
        &original,
    )?;
    let original = original.join("package");

    let folder = output.join(NAME);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    let root = folder.join(nova_app_manifest::ROOT);
    linux::copy_shell(&root)?;
    linux::copy_tools(&root)?;
    let program = original.join("claude");
    fs::copy(&program, root.join("usr/bin/claude"))?;
    linux::copy_libraries(&[program, GIT.into()], &root)?;
    image::execute(
        Command::new("cp")
            .args(["--dereference", "--parents", GIT, AUTHORITIES])
            .arg(&root),
    )?;
    fs::copy(original.join("LICENSE.md"), folder.join("licenze.txt"))?;
    fs::write(folder.join(nova_app_manifest::PROGRAM), PROGRAM)?;
    fs::write(folder.join(nova_app_manifest::FILE), manifest())?;

    let key = volume::system_key();
    let target = output.join(format!("{NAME}.nova"));
    package::write(&folder, &key, &target)?;
    package::seal(&folder, &key)?;
    println!("{}: {} byte", target.display(), target.metadata()?.len());
    println!("Contiene un programma di Anthropic: è per questo computer, non va pubblicato.");
    Ok(())
}

/// Il pacchetto, se [`create`] l'ha preparato.
pub(crate) fn package() -> Option<PathBuf> {
    folder().ok()?;
    let path = output().join(format!("{NAME}.nova"));
    path.is_file().then_some(path)
}

/// Mette l'applicazione nel disco di una macchina virtuale, con collegamenti agli stessi file.
pub(crate) fn install(content: &Path) -> Result<(), Error> {
    let applications = content.join("programmi/applicazioni");
    fs::create_dir_all(&applications)?;
    image::execute(
        Command::new("cp")
            .arg("-al")
            .arg(folder()?)
            .arg(applications.join(NAME)),
    )
}

#[cfg(test)]
mod tests {
    use nova_app_manifest::{Manifest, Platform};

    use super::*;

    #[test]
    fn manifest_is_valid() {
        let manifest = Manifest::parse(&manifest()).unwrap();
        assert_eq!(manifest.name, NAME);
        assert_eq!(manifest.version.to_string(), VERSION);
        assert_eq!(manifest.platform, Platform::Linux);
        assert!(manifest.uses_terminal);
        assert_eq!(manifest.memory, Some(2048));
    }
}
