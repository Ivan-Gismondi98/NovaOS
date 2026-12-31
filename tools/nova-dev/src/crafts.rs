//! Pacchetti delle applicazioni di ArtCraft, di NotepadRR, di RSCode, di VSCodium e di Brave: il programma ufficiale per Linux, non modificato,
//! e le librerie di Ubuntu con cui disegna senza scheda grafica. Non fanno parte del sistema: chi le vuole le installa.
//!
//! Versioni e impronte sono fissate qui. Le prove sono in docs/apps/artcraft.md,
//! docs/apps/notepadrr.md e docs/apps/rscode.md.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::engine::owner;
use crate::package::{self, read_key};
use crate::release::{add, write};
use crate::{Error, image, limine, linux, modules, progress, volume};

pub(crate) struct Craft {
    pub(crate) name: &'static str,
    title: &'static str,
    description: &'static str,
    version: &'static str,
    sha256: &'static str,
    /// MiB che può usare.
    memory: u32,
    origin: Origin,
}

/// Chi pubblica il programma, e come.
#[derive(PartialEq, Eq)]
enum Origin {
    /// Un archivio per ogni sistema, con il programma da riga di comando.
    ArtCraft,
    /// Un pacchetto per Ubuntu.
    NotepadRR,
    /// Un archivio con il programma, chi esegue le estensioni e i loro file.
    RSCode,
    /// Un archivio con il programma, il motore di Chromium e i loro file.
    VSCodium,
    /// Un pacchetto per Ubuntu, con il motore di Chromium.
    Brave,
}

pub(crate) const CRAFTS: [Craft; 22] = [
    Craft {
        name: "wordcraft",
        title: "WordCraft",
        description: "Scrive documenti e apre quelli di Word",
        version: "0.22.0",
        sha256: "44e619c10939af38dc94b10a5092f3d427899b1dafad6119a5b82aea800d6293",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "gridcraft",
        title: "GridCraft",
        description: "Fogli di calcolo, anche quelli di Excel",
        version: "0.20.0",
        sha256: "c990bb81168d50382ac5194b09cb93db4cd37a21ccd517c190f5557f57233165",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "deckcraft",
        title: "DeckCraft",
        description: "Presentazioni, anche quelle di PowerPoint",
        version: "0.21.0",
        sha256: "d2a1687892d614aa22e727b9b90d459ce563fc2709c7a3f47462cf70e164a65e",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "pdfcraft",
        title: "PDFCraft",
        description: "Legge, unisce e modifica i PDF",
        version: "0.23.2",
        sha256: "82285d45bd9ca450ac4531328d45bb25f1a6063ce9a8ef3e80ca76578ea4857e",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "photocraft",
        title: "PhotoCraft",
        description: "Immagini a livelli, anche quelle di Photoshop",
        version: "0.25.0",
        sha256: "3fa2fd2bd61b9ed7703b2a7fabf7fe374d3dbf2318388fcf30605d076392038c",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "vectorcraft",
        title: "VectorCraft",
        description: "Disegni vettoriali e illustrazioni",
        version: "0.27.0",
        sha256: "1d1beaa36fb701c503a2b4973bd9d9a402f355779b6b688e3755a8483a2e18f7",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "filmcraft",
        title: "FilmCraft",
        description: "Montaggio di video, colore e suono",
        version: "0.21.1",
        sha256: "899e882e0b09ecbb7f3903b3babc61e774fb9c517074e3f0c47afb1b91b9a172",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "lightcraft",
        title: "LightCraft",
        description: "Raccoglie e sviluppa le fotografie",
        version: "0.24.0",
        sha256: "d350154b80d9f28b03f3f7df3d3d252c425a5934005fcee23aed6d1609739f87",
        memory: 2048,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "effectcraft",
        title: "EffectCraft",
        description: "Grafica in movimento ed effetti visivi",
        version: "0.27.0",
        sha256: "dc9374a70cc151a4a00ceea2dbfa0e90181c6fa89d74d111890794a62c0cb285",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "anicraft",
        title: "AniCraft",
        description: "Animazioni disegnate in due dimensioni",
        version: "0.3.0",
        sha256: "c83b78c1293bf37920aefe8bdca4443cf1d53fec450499872fc7fe5243eb114d",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "designcraft",
        title: "DesignCraft",
        description: "Impagina libri, riviste e volantini",
        version: "0.23.0",
        sha256: "571fbaac477cabaf8f4d65a9a03e00d14fd355dbaccbd54107c9c56ded4f5c14",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "figcraft",
        title: "FigCraft",
        description: "Progetta interfacce e prototipi",
        version: "0.21.0",
        sha256: "89efe1ee3cfdd1db99afe319428045041509a1dec1e64addcdd3e06662e567b7",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "texturecraft",
        title: "TextureCraft",
        description: "Dipinge le superfici di oggetti in tre dimensioni",
        version: "0.7.4",
        sha256: "7a7c7bfdb5acd432bf98ef8059b958700e5aa5fa6860a226ac2902127f46c332",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "materialcraft",
        title: "MaterialCraft",
        description: "Crea materiali per oggetti in tre dimensioni",
        version: "0.5.0",
        sha256: "f7a3edc749fb650e0504d7256019d9f54fb9f626b420f29c94b8f8225ff03f39",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "soundcraft",
        title: "SoundCraft",
        description: "Registra, modifica e mixa l'audio",
        version: "0.21.0",
        sha256: "865c004305f8704fc5568b94a28db6f6ce5c2809a0a3ce34a02f62c07fdacf98",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "cadcraft",
        title: "CADCraft",
        description: "Disegno tecnico in due e tre dimensioni",
        version: "0.22.1",
        sha256: "591a1f8041c3142cabd25849e2771823ba9490b6f6a485b18eb8595e5c36cd2b",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "stencilcraft",
        title: "StencilCraft",
        description: "Prepara sagome per macchine da taglio",
        version: "0.1.1",
        sha256: "4aa994f8d767f2621b50035d128fad9d424b00945b1591e2132136441d604d36",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "craft-anything",
        title: "Craft Anything",
        description: "Studia programmi e siti per ricrearli con l'IA",
        version: "0.7.0",
        sha256: "841e9967166df83413f03642c367716fd3f0f0175d5b3dc8617d5e79502b9df5",
        memory: 1536,
        origin: Origin::ArtCraft,
    },
    Craft {
        name: "notepadrr",
        title: "NotepadRR",
        description: "Scrive testi e codice, in più schede",
        version: "1.0.3",
        sha256: "6b92bd3fede60ca99b2bf041c6169fc272f6a54bdc0b9418cfaf04974db35623",
        memory: 1536,
        origin: Origin::NotepadRR,
    },
    Craft {
        name: "rscode",
        title: "RSCode",
        description: "Scrive programmi, come Visual Studio Code",
        // La quarta parte, 6, conta le versioni di RSCode: qui i numeri sono tre.
        version: "1.151.0",
        sha256: "e1436de5e958bd32ff80496aff826d7d4e5cdbf42897a25ee2b7ca8841252b5a",
        memory: 2048,
        origin: Origin::RSCode,
    },
    Craft {
        name: "codium",
        title: "VSCodium",
        description: "Scrive programmi: Visual Studio Code senza le parti riservate di Microsoft",
        version: "1.143.17232",
        sha256: "ca1895aa040bd91a09c709d79eac7862d8c1aa0237fdc25b503deeb8bcd87efd",
        memory: 4096,
        origin: Origin::VSCodium,
    },
    Craft {
        name: "brave",
        title: "Brave",
        description: "Naviga in Internet bloccando annunci e tracciatori",
        version: "1.101.68",
        sha256: "b42cd44a50005c4bae9779ce6376051336722da3de0672fb5260d9c472a0cb25",
        memory: 4096,
        origin: Origin::Brave,
    },
];

/// Posizioni in [`CRAFTS`].
pub(crate) const WORDCRAFT: usize = 0;
pub(crate) const GRIDCRAFT: usize = 1;
pub(crate) const DECKCRAFT: usize = 2;
pub(crate) const PDFCRAFT: usize = 3;
pub(crate) const SOUNDCRAFT: usize = 14;
pub(crate) const NOTEPADRR: usize = 18;
pub(crate) const RSCODE: usize = 19;
pub(crate) const VSCODIUM: usize = 20;
pub(crate) const BRAVE: usize = 21;

const SOURCE: &str = "https://github.com/storytold";
const NOTEPADRR_SOURCE: &str = "https://github.com/0xymg/notepadrr/releases/download/v1.0.3";
const NOTEPADRR_PACKAGE: &str = "NotepadRR-1.0.3-88-linux-x86_64.deb";
const RSCODE_SOURCE: &str = "https://github.com/rokartur/rscode/releases/download/v1.151.0.6";
const RSCODE_PACKAGE: &str = "RSCode-1.151.0.6-linux-x64.tar.gz";
/// I file di RSCode, che li cerca accanto a sé.
const RSCODE_FILES: &str = "resources/app";
const VSCODIUM_SOURCE: &str = "https://github.com/VSCodium/vscodium/releases/download";
/// Ciò che non serve: chi avvia il programma su Linux, chi vi prepara il recinto con i permessi dell'amministratore e chi
/// invia a Internet le informazioni sugli errori.
const VSCODIUM_UNUSED: [&str; 3] = ["bin", "chrome-sandbox", "chrome_crashpad_handler"];
/// Si caricano durante l'esecuzione.
const VSCODIUM_LOADED: [&str; 6] = [
    "libsoftokn3.so",
    "libfreeblpriv3.so",
    "libnssckbi.so",
    "libfreebl3.so",
    // La serve chi legge la disposizione dei tasti.
    "libxkbfile.so.1",
    // La serve il componente del terminale interno.
    "libutil.so.1",
];
/// Il programma tiene su disco ciò che prepara per disegnare solo se può vederlo in memoria mentre lo cambia, e qui non
/// si può. Senza `--jitless` il programma chiederebbe memoria insieme modificabile ed eseguibile, che NOVA OS vieta. Il
/// recinto dei processi che mostrano le pagine resta acceso: qui non va mai aggiunto `--no-sandbox`.
///
/// La prima volta l'editor non sa ancora di avere l'italiano: [`language_list`] glielo dice.
const VSCODIUM_START: &str = "#!/bin/sh\n\
    export SHELL=/usr/bin/bash\n\
    if [ ! -e /dati/codium/languagepacks.json ]; then\n\
    mkdir -p /dati/codium\n\
    cp /applicazione/lingue.json /dati/codium/languagepacks.json\n\
    fi\n\
    exec /applicazione/codium --locale=it --disable-gpu --disable-gpu-shader-disk-cache \
    --ozone-platform=wayland --js-flags=--jitless --force-disable-user-env \
    --user-data-dir=/dati/codium --extensions-dir=/dati/codium-estensioni \"$@\"\n";
/// L'italiano di Microsoft per lo stesso editor, con licenza MIT: l'ultima raccolta che questa versione accetta. Ciò che è
/// nato dopo resta in inglese.
const ITALIAN_COMMIT: &str = "0f157dee0cdcbf58cdf51a221ee94751c7f35e75";
const ITALIAN_SHA256: &str = "911f6f8e0111e9b610b7e054896ec6a68b1331a05cfab9ec44a552ba6b78b38e";
const ITALIAN_NAME: &str = "ms-ceintl.vscode-language-pack-it";
const ITALIAN_VERSION: &str = "1.131.0";
/// L'impronta MD5 di nome e versione, con cui l'editor riconosce la raccolta.
const ITALIAN_MARK: &str = "8bb7ca527193098d6cf50c300425bd92";
const BRAVE_SOURCE: &str = "https://github.com/brave/brave-browser/releases/download";
/// Come [`VSCODIUM_UNUSED`], e ciò che serve solo a installarlo e aggiornarlo su Linux.
const BRAVE_UNUSED: [&str; 8] = [
    "brave-browser",
    "chrome-sandbox",
    "chrome_crashpad_handler",
    "chrome-management-service",
    "libqt5_shim.so",
    "libqt6_shim.so",
    "apparmor.d",
    "cron",
];
/// Come [`VSCODIUM_START`], compreso il recinto. La versione è uscita il 22 dicembre 2026: dopo trenta giorni una pagina
/// avvisa a ogni avvio che ne serve una nuova. La cartella dei file scaricati avrebbe un nome inglese.
const BRAVE_START: &str = "#!/bin/sh\n\
    if [ \"$(date +%s)\" -gt $((1797897600 + 30 * 86400)) ]; then\n\
    set -- file:///applicazione/versione-vecchia.html \"$@\"\n\
    fi\n\
    export LANGUAGE=it\n\
    settings=\"${XDG_CONFIG_HOME:-$HOME/.config}\"\n\
    mkdir -p \"$settings\"\n\
    echo 'XDG_DOWNLOAD_DIR=\"$HOME/Scaricati\"' > \"$settings/user-dirs.dirs\"\n\
    exec /applicazione/brave --disable-gpu --disable-gpu-shader-disk-cache \
    --ozone-platform=wayland --js-flags=--jitless --password-store=basic \
    --no-first-run --no-default-browser-check --disable-breakpad \
    --user-data-dir=/dati/brave \"$@\"\n";
/// Le password aspettano la cassaforte dei segreti di NOVA OS. Nessun dato sull'uso, nulla resta aperto senza finestre, e
/// non si scaricano da soli modelli di molti gigabyte.
const BRAVE_POLICY: &str = r#"{
  "PasswordManagerEnabled": false,
  "MetricsReportingEnabled": false,
  "BraveP3AEnabled": false,
  "BraveStatsPingEnabled": false,
  "BackgroundModeEnabled": false,
  "GenAILocalFoundationalModelSettings": 1
}
"#;
const BRAVE_IS_OLD: &str = r#"<!doctype html>
<html lang="it">
<meta charset="utf-8">
<title>Brave va aggiornato</title>
<style>body { font: 18px sans-serif; max-width: 36em; margin: 4em auto; padding: 0 1em }</style>
<h1>Questa versione di Brave ha più di 30 giorni</h1>
<p>I browser correggono difetti di sicurezza quasi ogni settimana. Finché non installi una versione nuova, evita i siti
che non conosci e quelli in cui entri con un account.</p>
<p>NOVA Browser si aggiorna invece insieme al sistema.</p>
</html>
"#;
/// I processi con cui WebKit mostra le pagine, che RSCode usa per le anteprime.
const PAGES: &str = "usr/lib/x86_64-linux-gnu/webkit2gtk-4.1";
/// Ciò che GTK cerca per le proprie finestre: come riconoscere un'immagine, e le impostazioni con i loro valori. Senza si
/// interrompe appena ne apre una. Con il pacchetto di Ubuntu che li crea.
const GTK_FILES: [(&str, &str); 2] = [
    ("usr/share/mime/mime.cache", "shared-mime-info"),
    (
        "usr/share/glib-2.0/schemas/gschemas.compiled",
        "libgtk-3-common",
    ),
];
/// Chi non ha caratteri propri usa quelli del sistema.
const FONTS: &str = "usr/share/fonts/truetype/dejavu";
/// Senza queste impostazioni un programma che chiede un carattere a larghezza fissa ne riceve uno qualsiasi.
const FONT_SETTINGS: &str = r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig>
  <dir>/usr/share/fonts</dir>
  <cachedir>/dati/caratteri</cachedir>
  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>
  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>
  <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias>
</fontconfig>
"#;
/// Disegna con il processore ciò che di solito fa una scheda grafica.
const DRIVER: &str = "libvulkan_lvp.so";
/// Il programma le carica durante l'esecuzione, quindi non risultano tra le sue.
const LOADED: [&str; 5] = [
    DRIVER,
    "libvulkan.so.1",
    "libwayland-client.so.0",
    "libwayland-cursor.so.0",
    "libxkbcommon.so.0",
];
/// Dove Ubuntu tiene le librerie.
const LIBRARIES: &str = "usr/lib/x86_64-linux-gnu";
/// File di Ubuntu che servono a ogni applicazione, e il pacchetto che li contiene.
const NEEDED: [(&str, &str); 6] = [
    (DRIVER, "mesa-vulkan-drivers"),
    ("libvulkan.so.1", "libvulkan1"),
    ("libwayland-client.so.0", "libwayland-client0"),
    ("libwayland-cursor.so.0", "libwayland-cursor0"),
    ("libxkbcommon.so.0", "libxkbcommon0"),
    ("../../share/X11/xkb", "xkb-data"),
];
const FONTS_NEEDED: (&str, &str) = ("../../share/fonts/truetype/dejavu", "fonts-dejavu-core");
/// Dice alla seconda di usare la prima.
const DRIVERS: &str = "usr/share/vulkan/icd.d/lvp_icd.json";
/// Le disposizioni della tastiera, senza le quali il programma si interrompe.
const KEYBOARD: &str = "usr/share/X11/xkb";

/// Spazio da aggiungere al disco di una macchina virtuale.
pub(crate) const fn space(index: usize) -> u64 {
    if index >= RSCODE {
        1500 << 20
    } else {
        700 << 20
    }
}

pub(crate) fn find(name: &str) -> Result<&'static Craft, Error> {
    let craft = CRAFTS.iter().find(|craft| craft.name == name);
    craft.ok_or_else(|| {
        let names: Vec<&str> = CRAFTS.iter().map(|craft| craft.name).collect();
        format!(
            "applicazione sconosciuta: {name}. Ci sono: {}",
            names.join(", ")
        )
        .into()
    })
}

fn output() -> PathBuf {
    progress::root().join("target/nova/artcraft")
}

impl Craft {
    fn manifest(&self) -> String {
        let Self {
            name,
            title,
            description,
            version,
            memory,
            ..
        } = self;
        let publisher = match self.origin {
            Origin::ArtCraft => "ArtCraft Team",
            Origin::NotepadRR => "Yunus Melih Gözütok",
            Origin::RSCode => "Artur Rok",
            Origin::VSCodium => "VSCodium",
            Origin::Brave => "Brave Software",
        };
        // Le altre applicazioni suonano, ma non registrano.
        let microphone = match *name {
            "soundcraft" => "permesso = microfono: Registrare voce e strumenti\n",
            _ => "",
        };
        let network = match self.origin {
            Origin::Brave => "permesso = rete: Aprire i siti\n",
            _ => "",
        };
        format!(
            "identificativo = {name}\nnome = {title}\nversione = {version}\neditore = {publisher}\n\
             descrizione = {description}\nambiente = linux\nfinestre = sì\nmemoria = {memory}\n\
             permesso = documenti: Aprire i tuoi file\n\
             permesso = modifica-documenti: Salvare i tuoi file\n\
             permesso = appunti: Incollare ciò che hai copiato\n{microphone}{network}"
        )
    }

    /// Cartella dell'applicazione installata, preparata da [`create`].
    pub(crate) fn folder(&self) -> Result<PathBuf, Error> {
        let folder = output().join(self.name);
        if folder.join(nova_app_manifest::SEAL).exists() {
            return Ok(folder);
        }
        Err(format!(
            "{} non è pronto: cargo nova craft {} --test",
            self.title, self.name
        )
        .into())
    }

    /// Contenuto di un documento, letto dal programma ufficiale da riga di comando.
    pub(crate) fn read(&self, command: &[&str], document: &Path) -> Result<String, Error> {
        let Self { name, version, .. } = self;
        let program = output().join(format!(
            "originali/{name}-{version}-linux-x86_64/bin/{name}-cli"
        ));
        let result = Command::new(program).args(command).arg(document).output()?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
        }
        Ok(String::from_utf8(result.stdout)?)
    }

    /// I pacchetti di Ubuntu che mancano per preparare questa applicazione.
    fn missing(&self) -> Vec<&'static str> {
        let others: &[(&str, &str)] = match self.origin {
            Origin::ArtCraft => &[],
            Origin::NotepadRR => &[
                ("libxkbcommon-x11.so.0", "libxkbcommon-x11-0"),
                FONTS_NEEDED,
            ],
            Origin::RSCode => &[
                ("webkit2gtk-4.1/WebKitWebProcess", "libwebkit2gtk-4.1-0"),
                FONTS_NEEDED,
            ],
            Origin::VSCodium | Origin::Brave => &[
                ("libgtk-3.so.0", "libgtk-3-0t64"),
                ("libnss3.so", "libnss3"),
                ("libxkbfile.so.1", "libxkbfile1"),
                FONTS_NEEDED,
            ],
        };
        let folder = Path::new("/").join(LIBRARIES);
        NEEDED
            .iter()
            .chain(others)
            .filter(|(file, _)| !folder.join(file).exists())
            .map(|(_, package)| *package)
            .collect()
    }

    /// Cartella con il programma ufficiale, controllato: contiene `bin` e `share`.
    fn download(&self, output: &Path) -> Result<PathBuf, Error> {
        let Self { name, version, .. } = self;
        if self.origin == Origin::NotepadRR {
            let archive = output.join(NOTEPADRR_PACKAGE);
            fetch(
                &format!("{NOTEPADRR_SOURCE}/{NOTEPADRR_PACKAGE}"),
                &archive,
                self.sha256,
            )?;
            let folder = output.join("originali").join(format!("{name}-{version}"));
            fs::create_dir_all(&folder)?;
            image::execute(
                Command::new("dpkg-deb")
                    .arg("--extract")
                    .arg(archive)
                    .arg(&folder),
            )?;
            return Ok(folder.join("usr"));
        }
        if self.origin == Origin::Brave {
            let title = format!("brave-browser_{version}_amd64.deb");
            let archive = output.join(&title);
            let url = format!("{BRAVE_SOURCE}/v{version}/{title}");
            fetch(&url, &archive, self.sha256)?;
            let folder = output.join("originali").join(format!("{name}-{version}"));
            fs::create_dir_all(&folder)?;
            image::execute(
                Command::new("dpkg-deb")
                    .arg("--extract")
                    .arg(archive)
                    .arg(&folder),
            )?;
            return Ok(folder.join("opt/brave.com/brave"));
        }
        if self.origin == Origin::RSCode {
            let folder = output.join("originali").join(format!("{name}-{version}"));
            unpack(
                &format!("{RSCODE_SOURCE}/{RSCODE_PACKAGE}"),
                &output.join(RSCODE_PACKAGE),
                self.sha256,
                &folder,
            )?;
            return Ok(folder.join("RSCode-linux-x64"));
        }
        if self.origin == Origin::VSCodium {
            let title = format!("VSCodium-linux-x64-{version}.tar.gz");
            let folder = output.join("originali").join(format!("{name}-{version}"));
            unpack(
                &format!("{VSCODIUM_SOURCE}/{version}/{title}"),
                &output.join(title),
                self.sha256,
                &folder,
            )?;
            return Ok(folder);
        }
        let title = format!("{name}-{version}-linux-x86_64");
        let archive = output.join(format!("{title}.tar.gz"));
        let folder = output.join("originali");
        let url = format!("{SOURCE}/{name}/releases/download/v{version}/{title}.tar.gz");
        unpack(&url, &archive, self.sha256, &folder)?;
        Ok(folder.join(title))
    }
}

/// I pacchetti che [`create`] ha preparato.
pub(crate) fn packages() -> impl Iterator<Item = PathBuf> {
    CRAFTS.iter().filter_map(|craft| {
        craft.folder().ok()?;
        let path = output().join(format!("{}.nova", craft.name));
        path.is_file().then_some(path)
    })
}

fn fetch(url: &str, archive: &Path, sha256: &str) -> Result<(), Error> {
    if !archive.is_file() || limine::sha256(archive)? != sha256 {
        eprintln!("Scarico {url}");
        limine::download(url, archive)?;
        limine::verify(archive, sha256)?;
    }
    Ok(())
}

/// Scarica un archivio, se manca o non è quello atteso, e lo apre in `folder`.
pub(crate) fn unpack(url: &str, archive: &Path, sha256: &str, folder: &Path) -> Result<(), Error> {
    fs::create_dir_all(folder)?;
    fetch(url, archive, sha256)?;
    image::execute(
        Command::new("tar")
            .args(["--extract", "--no-same-owner", "--file"])
            .arg(archive)
            .arg("--directory")
            .arg(folder),
    )
}

/// Senza `path` si usa la chiave di prova.
pub(crate) fn create(name: &str, path: Option<&Path>) -> Result<(), Error> {
    let craft = find(name)?;
    let key = path.map_or_else(|| Ok(volume::system_key()), read_key)?;
    if path.is_some() && key.public() == volume::system_key().public() {
        return Err("la chiave di prova non può firmare un pacchetto da pubblicare".into());
    }
    let missing = craft.missing();
    if !missing.is_empty() {
        return Err(format!("mancano dei pacchetti di Ubuntu: {}", missing.join(", ")).into());
    }
    let output = output();
    fs::create_dir_all(&output)?;
    let original = craft.download(&output)?;

    let folder = output.join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    let system = folder.join(nova_app_manifest::ROOT);
    for path in ["lib64", "usr/share/vulkan/icd.d", "usr/share/X11"] {
        fs::create_dir_all(system.join(path))?;
    }
    let program = folder.join(nova_app_manifest::PROGRAM);
    let is_rscode = craft.origin == Origin::RSCode;
    let is_vscodium = craft.origin == Origin::VSCodium;
    let is_brave = craft.origin == Origin::Brave;
    let has_chromium = is_vscodium || is_brave;
    let mut sources: Vec<PathBuf> = LOADED.map(linux::library).into();
    if is_rscode {
        fs::copy(original.join(name), &program)?;
        fs::copy(original.join("bun"), folder.join("bun"))?;
        sources.push(folder.join("bun"));
        modules::copy(&original.join(RSCODE_FILES), &folder.join(RSCODE_FILES))?;
        let pages = system.join(PAGES);
        fs::create_dir_all(pages.join("injected-bundle"))?;
        for file in [
            "WebKitNetworkProcess",
            "WebKitWebProcess",
            "injected-bundle/libwebkit2gtkinjectedbundle.so",
        ] {
            let from = Path::new("/").join(PAGES).join(file);
            fs::copy(&from, pages.join(file))?;
            sources.push(from);
        }
    } else if has_chromium {
        image::execute(
            Command::new("cp")
                .arg("--recursive")
                .arg("--dereference")
                .arg(original.join("."))
                .arg(&folder),
        )?;
        let unused = if is_brave {
            &BRAVE_UNUSED[..]
        } else {
            &VSCODIUM_UNUSED
        };
        for name in unused {
            let path = folder.join(name);
            if path.is_dir() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        if is_brave {
            fs::write(folder.join("versione-vecchia.html"), BRAVE_IS_OLD)?;
            let policies = system.join("etc/brave/policies/managed");
            fs::create_dir_all(&policies)?;
            fs::write(policies.join("nova.json"), BRAVE_POLICY)?;
            fs::write(&program, BRAVE_START)?;
            // Bastano a chi lo avvia.
            for (tool, target) in [
                ("dash", "bin/sh"),
                ("date", "usr/bin/date"),
                ("mkdir", "usr/bin/mkdir"),
            ] {
                let (source, target) = (Path::new("/usr/bin").join(tool), system.join(target));
                fs::create_dir_all(target.parent().unwrap_or(&system))?;
                fs::copy(&source, target)?;
                sources.push(source);
            }
            // Senza, i nomi dei file con lettere accentate non si possono usare.
            let locales = system.join("usr/lib/locale");
            fs::create_dir_all(&locales)?;
            image::execute(
                Command::new("cp")
                    .args(["--recursive", "/usr/lib/locale/C.utf8"])
                    .arg(locales),
            )?;
        } else {
            fs::write(&program, VSCODIUM_START)?;
            linux::copy_shell_with_tools(&system)?;
            add_italian(&output, &folder)?;
        }
        sources.push(original.join(name));
        sources.extend(VSCODIUM_LOADED.map(linux::library));
    } else {
        fs::copy(original.join("bin").join(name), &program)?;
    }
    // Caratteri e modelli: il programma li cerca anche accanto a sé.
    let data = original.join("share").join(name);
    if craft.origin == Origin::ArtCraft && data.is_dir() {
        for entry in fs::read_dir(data)? {
            image::execute(
                Command::new("cp")
                    .args(["--recursive", "--dereference"])
                    .arg(entry?.path())
                    .arg(&folder),
            )?;
        }
    }
    if !has_chromium {
        sources.push(program);
    }
    linux::copy_libraries(&sources, &system)?;
    let libraries = system.join("lib/x86_64-linux-gnu");
    for library in LOADED {
        fs::copy(linux::library(library), libraries.join(library))?;
    }
    if has_chromium {
        for library in VSCODIUM_LOADED {
            fs::copy(linux::library(library), libraries.join(library))?;
        }
        for (file, package) in GTK_FILES {
            let (from, to) = (Path::new("/").join(file), system.join(file));
            if !from.exists() {
                return Err(format!("{} assente. Installare {package}", from.display()).into());
            }
            fs::create_dir_all(to.parent().unwrap_or(&system))?;
            fs::copy(from, to)?;
        }
        // Resta accanto al programma, che lo cerca lì.
        if is_vscodium {
            fs::remove_file(libraries.join("libffmpeg.so"))?;
        }
    }
    // Chi suona usa le descrizioni di ALSA.
    let has_sound = libraries.join("libasound.so.2").exists();
    if has_sound {
        linux::copy_sound_files(&system)?;
    }
    let needs_fonts = craft.origin != Origin::ArtCraft;
    if needs_fonts {
        let fonts = Path::new("/").join(FONTS);
        fs::create_dir_all(system.join("usr/share/fonts"))?;
        image::execute(
            Command::new("cp")
                .args(["--recursive", "--dereference"])
                .arg(fonts)
                .arg(system.join("usr/share/fonts")),
        )?;
        if has_chromium {
            let folder = system.join("etc/fonts");
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("fonts.conf"), FONT_SETTINGS)?;
        }
    }
    let keyboard = Path::new("/").join(KEYBOARD);
    image::execute(
        // Un pacchetto non contiene collegamenti.
        Command::new("cp")
            .args(["--recursive", "--dereference"])
            .arg(keyboard)
            .arg(system.join("usr/share/X11")),
    )?;
    fs::write(
        system.join(DRIVERS),
        format!(
            "{{\"file_format_version\": \"1.0.0\", \"ICD\": {{\"api_version\": \"1.3.0\", \
             \"library_path\": \"/lib/x86_64-linux-gnu/{DRIVER}\"}}}}\n"
        ),
    )?;
    let conditions = if is_rscode {
        let conditions = output.join("originali").join(format!("{name}-condizioni"));
        fs::create_dir_all(&conditions)?;
        for file in ["LICENSE.txt", "NOTICE.txt", "ThirdPartyNotices.txt"] {
            fs::copy(
                original.join(RSCODE_FILES).join(file),
                conditions.join(file),
            )?;
        }
        conditions
    } else if is_vscodium {
        let conditions = output.join("originali").join(format!("{name}-condizioni"));
        fs::create_dir_all(&conditions)?;
        for file in ["LICENSE.txt", "ThirdPartyNotices.txt"] {
            fs::copy(
                original.join(RSCODE_FILES).join(file),
                conditions.join(file),
            )?;
        }
        fs::copy(
            italian(&output).join("LICENSE.md"),
            conditions.join("Italiano.txt"),
        )?;
        conditions
    } else if is_brave {
        let conditions = output.join("originali").join(format!("{name}-condizioni"));
        fs::create_dir_all(&conditions)?;
        fs::copy(original.join("LICENSE"), conditions.join("LICENSE.txt"))?;
        conditions
    } else {
        original.join("share/doc").join(name)
    };
    let text = licenses(
        &conditions,
        &libraries,
        &[
            (has_sound, format!("{}/alsa.conf", linux::SOUND_FILES)),
            (needs_fonts, format!("/{FONTS}/DejaVuSans.ttf")),
            // Il file che si copia nasce durante l'installazione da questi, e non appartiene a nessun pacchetto.
            (
                has_chromium,
                String::from("/usr/share/mime/packages/freedesktop.org.xml"),
            ),
            (
                has_chromium,
                String::from(
                    "/usr/share/glib-2.0/schemas/org.gtk.Settings.FileChooser.gschema.xml",
                ),
            ),
        ],
    )?;
    write(&folder.join("licenze.txt"), text.as_bytes())?;
    fs::write(folder.join(nova_app_manifest::FILE), craft.manifest())?;

    let target = output.join(format!("{name}.nova"));
    package::write(&folder, &key, &target)?;
    package::seal(&folder, &key)?;
    println!("{}: {} byte", target.display(), target.metadata()?.len());
    if path.is_none() {
        println!("Firmato con la chiave di prova, che chiunque conosce: non va pubblicato.");
    }
    Ok(())
}

/// Dove si apre la raccolta delle lingue.
fn italian(output: &Path) -> PathBuf {
    output.join(format!("originali/vscode-loc-{ITALIAN_COMMIT}"))
}

/// Mette l'italiano tra le estensioni comprese nell'editor, che non si possono togliere per errore.
fn add_italian(output: &Path, folder: &Path) -> Result<(), Error> {
    unpack(
        &format!("https://codeload.github.com/microsoft/vscode-loc/tar.gz/{ITALIAN_COMMIT}"),
        &output.join("vscode-loc.tar.gz"),
        ITALIAN_SHA256,
        &output.join("originali"),
    )?;
    let from = italian(output).join("i18n/vscode-language-pack-it");
    let place = format!("{RSCODE_FILES}/extensions/{ITALIAN_NAME}");
    let to = folder.join(&place);
    fs::create_dir_all(&to)?;
    image::execute(
        Command::new("cp")
            .arg("--recursive")
            .arg(from.join("package.json"))
            .arg(from.join("translations"))
            .arg(&to),
    )?;
    let description = fs::read_to_string(from.join("package.json"))?;
    let list = language_list(&description, &format!("/applicazione/{place}"));
    fs::write(folder.join("lingue.json"), list.ok_or("raccolta inattesa")?)?;
    Ok(())
}

/// L'elenco delle lingue che l'editor scrive da solo durante il primo avvio, troppo tardi per usarlo. `description` è il
/// `package.json` della raccolta, installata in `place`.
fn language_list(description: &str, place: &str) -> Option<String> {
    let value = |line: &str, key: &str| {
        let line = line.trim().strip_prefix(&format!("\"{key}\": \""))?;
        Some(line.trim_end_matches(',').strip_suffix('"')?.to_owned())
    };
    if value(
        description
            .lines()
            .find(|line| line.contains("\"version\""))?,
        "version",
    )? != ITALIAN_VERSION
    {
        return None;
    }
    let (_, translations) = description.split_once("\"translations\"")?;
    let lines: Vec<&str> = translations.lines().collect();
    let files: Vec<String> = lines
        .windows(2)
        .filter_map(|pair| {
            let (id, path) = (value(pair[0], "id")?, value(pair[1], "path")?);
            Some(format!("\"{id}\":\"{place}/{}\"", path.strip_prefix("./")?))
        })
        .collect();
    if files.is_empty() {
        return None;
    }
    Some(format!(
        "{{\"it\":{{\"hash\":\"{ITALIAN_MARK}\",\"extensions\":[{{\"extensionIdentifier\":{{\"id\":\"{ITALIAN_NAME}\"}},\
         \"version\":\"{ITALIAN_VERSION}\"}}],\"translations\":{{{}}},\"label\":\"italiano\"}}}}",
        files.join(",")
    ))
}

/// I file di una cartella e delle sue sottocartelle.
fn list(folder: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        if path.is_dir() {
            list(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Condizioni dell'applicazione, di ciò che contiene e delle librerie di Ubuntu.
/// I file aggiunti sono in `others`, se ci sono.
fn licenses(original: &Path, libraries: &Path, others: &[(bool, String)]) -> Result<String, Error> {
    let mut text = String::new();
    let mut files = Vec::new();
    list(original, &mut files)?;
    files.sort();
    for file in files {
        // Le istruzioni per l'uso non sono condizioni.
        let name = file.strip_prefix(original)?;
        if name != Path::new("README.md") {
            add(&mut text, &file, name)?;
        }
    }
    let mut packages = BTreeSet::new();
    for file in fs::read_dir(libraries)? {
        let name = file?.file_name();
        packages.insert(owner(&format!(
            "*/x86_64-linux-gnu/{}",
            name.to_string_lossy()
        ))?);
    }
    packages.insert(owner(&format!("/{KEYBOARD}/rules/evdev"))?);
    for (is_present, file) in others {
        if *is_present {
            packages.insert(owner(file)?);
        }
    }
    println!("Pacchetti di Ubuntu: {packages:?}");
    for (name, version) in packages {
        let path = Path::new("/usr/share/doc").join(&name).join("copyright");
        add(&mut text, &path, Path::new(&format!("{name} {version}")))?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use nova_app_manifest::{Manifest, Platform};

    use super::*;

    #[test]
    fn languages_are_listed_for_the_editor() {
        let description = "{\n\t\"version\": \"1.131.0\",\n\t\"translations\": [\n\t{\n\t\"id\": \"vscode\",\n\t\"path\": \
                           \"./translations/main.i18n.json\"\n\t}, {\n\t\"id\": \"vscode.git\",\n\t\"path\": \"./g.json\"\n\t}]\n}";
        let list = language_list(description, "/x").unwrap();
        assert!(list.contains(
            "\"translations\":{\"vscode\":\"/x/translations/main.i18n.json\",\"vscode.git\":\"/x/g.json\"}"
        ));
        assert_eq!(list.matches('{').count(), list.matches('}').count());
        assert_eq!(
            language_list(&description.replace("1.131", "1.148"), "/x"),
            None
        );
        assert_eq!(language_list("{\"version\": \"1.131.0\"}", "/x"), None);
    }

    #[test]
    fn manifests_are_valid() {
        for craft in &CRAFTS {
            let manifest = Manifest::parse(&craft.manifest()).unwrap();
            assert_eq!(manifest.name, craft.name);
            assert_eq!(manifest.platform, Platform::Linux);
            assert_eq!(manifest.memory, Some(craft.memory));
            assert!(manifest.opens_windows);
        }
    }
}
