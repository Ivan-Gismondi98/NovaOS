//! Scarica e verifica i programmi che lavorano dentro le schede. Li scrivono i costruttori e non sono nel repository.
//!
//! Versione e impronta sono fissate qui. Vedere docs/decisions/0316-driver-realtek-rtl8821ce.md.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{Error, limine};

/// Versione di `linux-firmware`, la raccolta da cui li prendono anche i sistemi Linux.
const VERSION: &str = "20251125";
const WIFI: &str = "rtw8821c_fw.bin";
const WIFI_SHA256: &str = "2ef409bc418549fcf294061dd0cae1fc22fd9da79b60524950b25de18732f3f0";

/// Variabile con cui `drivers/nova-wireless-driver` riceve il percorso di [`wifi`].
pub(crate) const WIFI_VARIABLE: &str = "NOVA_RTL8821C_FIRMWARE";

/// Licenza da consegnare insieme a [`wifi`].
pub(crate) const WIFI_LICENSE: &str = "LICENSES/realtek-firmware.txt";

/// Programma delle schede Wi-Fi Realtek RTL8821CE, scaricato in `target/nova/` solo se manca o è alterato.
pub(crate) fn wifi(output_dir: &Path) -> Result<PathBuf, Error> {
    let folder = output_dir.join(format!("firmware-{VERSION}"));
    let file = folder.join(WIFI);
    if file.is_file() && limine::sha256(&file)? == WIFI_SHA256 {
        return Ok(file);
    }
    eprintln!("Scarico {WIFI}, il programma delle schede Wi-Fi Realtek");
    fs::create_dir_all(&folder)?;
    let url =
        format!("https://gitlab.com/kernel-firmware/linux-firmware/-/raw/{VERSION}/rtw88/{WIFI}");
    // Prende il nome definitivo solo dopo il controllo.
    let partial = file.with_extension("parziale");
    limine::download(&url, &partial)?;
    limine::verify(&partial, WIFI_SHA256)?;
    fs::rename(&partial, &file)?;
    Ok(file)
}
