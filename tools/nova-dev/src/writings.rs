//! Un'applicazione mostra testi cinesi, giapponesi e coreani con i caratteri installati a parte, e la finestra è uguale a
//! quella disegnata su Linux dagli stessi file.
//!
//! I testi e l'aspetto sono in `graphics/nova-ui-test`, `writings.rs`: vanno cambiati insieme.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nova_package::SecretKey;

use crate::check::wait_for;
use crate::components::see;
use crate::interaction::User;
use crate::screen::Place;
use crate::{Error, limine, package, progress, volume};

/// Noto Sans CJK 2.004, licenza OFL 1.1: un file per scrittura, con l'asse del peso.
const SOURCE: &str = "https://raw.githubusercontent.com/notofonts/noto-cjk/Sans2.004";
const LICENSE: (&str, &str) = (
    "LICENSE",
    "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2",
);
/// Pacchetto, nome per l'utente, sigla nel nome del file e impronta, in ordine alfabetico di pacchetto.
const FONTS: [(&str, &str, &str, &str); 4] = [
    (
        "caratteri-cinesi",
        "Caratteri cinesi semplificati",
        "SC",
        "d68bafcb48a2707749396aa12bbbd833cb70401f3a9a689fd2902c7e0d295964",
    ),
    (
        "caratteri-coreani",
        "Caratteri coreani",
        "KR",
        "9e1d729e7e2b36f9ef439da102f8c134c10aabe46f1c843bf0aca5c043b86f76",
    ),
    (
        "caratteri-giapponesi",
        "Caratteri giapponesi",
        "JP",
        "f4b373b226668ee33a6e54b02823dcd2d1209f17159f777421ae8c2275160369",
    ),
    (
        "caratteri-tradizionali",
        "Caratteri cinesi tradizionali",
        "TC",
        "ac091cc8cd19e848202afc8fe6d3809b4526c8fdbdb4be82da20c4f785949591",
    ),
];
const PREFERENCES: &str = "aspetto = scuro\ntema-scuro = cosmic\ntrasparenza = spenta\n";
/// Posto della finestra: il servizio grafico la apre al centro.
const PLACE: Place = Place {
    corner: (260, 149),
    size: (760, 540),
};

/// Scarica un file, se manca o è alterato.
fn download(path: &str, sha256: &str) -> Result<PathBuf, Error> {
    let folder = progress::root().join("target/nova/caratteri");
    fs::create_dir_all(&folder)?;
    let file = folder.join(path.rsplit('/').next().unwrap_or(path));
    if !file.is_file() || limine::sha256(&file)? != sha256 {
        eprintln!("Scarico i caratteri: {path}");
        limine::download(&format!("{SOURCE}/{path}"), &file)?;
        limine::verify(&file, sha256)?;
    }
    Ok(file)
}

fn font(name: &str, sha256: &str) -> Result<PathBuf, Error> {
    download(
        &format!("Sans/Variable/TTF/Subset/NotoSans{name}-VF.ttf"),
        sha256,
    )
}

/// Nome di Appunti nello scenario `scritture-scrivania`. Lo stesso è in `graphics/nova-desktop-test`,
/// `examples/scrivania/session.rs`: vanno cambiati insieme.
pub(crate) const NOTES: &str = "旅行ノート 여행";
/// Documenti dello stesso scenario, vedere `shell.rs` nella stessa cartella.
pub(crate) const DOCUMENTS: [(&str, &[u8]); 5] = [
    // Sequenza che cambia il titolo della finestra del terminale.
    ("titolo.txt", "\x1b]0;旅行ノート 여행 臺北\x07".as_bytes()),
    ("viaggio/東京.txt", "東京\n".as_bytes()),
    ("viaggio/서울.txt", "서울\n".as_bytes()),
    ("viaggio/北京.txt", "北京\n".as_bytes()),
    ("lingue.txt", "東京の桜は、とても美しい。|\n我们在北京见面吧。        |\n臺北的骨頭湯 ㄊㄤ         |\n서울에서 만나요 直接      |\nCiao                      |\n".as_bytes()),
];

/// I file dei caratteri, in ordine alfabetico di pacchetto.
pub(crate) fn fonts() -> Result<Vec<PathBuf>, Error> {
    let fonts = FONTS.into_iter();
    fonts
        .map(|(_, _, file, sha256)| font(file, sha256))
        .collect()
}

fn folder(content: &Path, name: &str, title: &str, rest: &str) -> Result<PathBuf, Error> {
    let folder = content.join("programmi/applicazioni").join(name);
    fs::create_dir_all(&folder)?;
    let manifest = format!(
        "identificativo = {name}\nnome = {title}\nversione = 1.0.0\neditore = Prova\n{rest}"
    );
    fs::write(folder.join(nova_app_manifest::FILE), manifest)?;
    Ok(folder)
}

pub(crate) fn install_fonts(content: &Path) -> Result<(), Error> {
    let license = download(LICENSE.0, LICENSE.1)?;
    for (name, title, file, sha256) in FONTS {
        let folder = folder(content, name, title, "tipo = caratteri\n")?;
        fs::copy(font(file, sha256)?, folder.join(nova_package::FONT))?;
        fs::copy(&license, folder.join(nova_package::FONT_LICENSE))?;
        package::seal(&folder, &volume::system_key())?;
    }
    Ok(())
}

/// Installa i caratteri, l'applicazione che li usa e l'aspetto che ha scelto l'utente.
pub(crate) fn install(content: &Path, program: &Path) -> Result<(), Error> {
    install_fonts(content)?;
    let folder = folder(content, "scritture", "Scritture", "")?;
    fs::copy(program, folder.join(nova_app_manifest::PROGRAM))?;
    package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    fs::create_dir_all(content.join("preferenze"))?;
    Ok(fs::write(
        content.join("preferenze/1000.txt"),
        format!("versione = 1\n{PREFERENCES}"),
    )?)
}

/// Disegna l'immagine attesa, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let mut arguments = vec![directory.to_path_buf()];
    arguments.extend(fonts()?);
    let arguments: Option<Vec<&str>> = arguments.iter().map(|path| path.to_str()).collect();
    let arguments = arguments.ok_or("percorso temporaneo non valido")?;
    volume::reference_writings(&[&["run", "--"], &arguments[..]].concat())
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Dispositivi di input pronti: 2", end)?;
    wait_for(log, "Scritture pronte", end)?;
    let mut user = User::connect("scritture", directory, log, end)?;
    see(&mut user, directory, "scritture", &PLACE)?;
    // La macchina può spegnersi prima che QEMU risponda: conta il messaggio.
    let _ = user.keys(&["alt", "f4"]);
    user.wait("Testi cinesi, giapponesi e coreani mostrati")
}
