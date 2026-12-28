//! Elenco dei caratteri del pacchetto, già preparato.
//!
//! Senza elenco fontconfig legge ogni carattere, e di quelli a larghezza fissa anche ogni lettera: più di diecimila piccole
//! letture. Con l'elenco le evita, ma lo accetta solo se riporta la data della cartella, che dipende dal momento
//! dell'installazione. Qui se ne prepara una copia con quella giusta.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;

const FONTS: &str = "/usr/share/fonts";
/// Preparato da `cargo nova engine`.
const LIST: &str = "/etc/fonts/elenco";
/// Dove `fonts.conf` dice di cercarlo.
const COPY: &str = "/tmp/caratteri";
/// Posizione della data nel formato `cache-9`: secondi su 32 bit, quattro byte vuoti e nanosecondi su 64. Se fosse
/// sbagliata, fontconfig rifiuterebbe l'elenco e leggerebbe i caratteri.
const DATE: usize = 48;

/// Un errore fa solo perdere tempo.
pub(crate) fn prepare() -> io::Result<()> {
    let list = fs::read_dir(LIST)?;
    let folder = fs::metadata(FONTS)?;
    let mut date = [0; 16];
    date[..4].copy_from_slice(&(folder.mtime() as i32).to_le_bytes());
    date[8..].copy_from_slice(&folder.mtime_nsec().to_le_bytes());
    fs::create_dir_all(COPY)?;
    for file in list {
        let file = file?;
        let mut content = fs::read(file.path())?;
        if let Some(place) = content.get_mut(DATE..DATE + date.len()) {
            place.copy_from_slice(&date);
        }
        fs::write(format!("{COPY}/{}", file.file_name().display()), content)?;
    }
    Ok(())
}
