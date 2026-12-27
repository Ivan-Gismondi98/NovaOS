//! Dischi esterni.

use std::path::PathBuf;

/// Disco collegato, con i suoi file in sola lettura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub name: String,
    pub path: PathBuf,
}

/// Dischi esterni del sistema, o le loro veci nelle prove.
pub trait Disks {
    /// Quelli collegati.
    fn look(&mut self) -> Vec<Disk>;

    /// Rende leggibile la cartella di un disco. Va chiamata prima di ogni lettura: può aver smesso di rispondere.
    fn open(&mut self, disk: &Disk) -> Result<(), String>;

    /// La cartella non serve più. Finché resta aperta altri programmi non possono modificare il disco, per esempio per
    /// una copia di sicurezza.
    fn close(&mut self, disk: &Disk);
}

/// Nessun disco esterno.
#[derive(Clone, Copy, Debug)]
pub struct NoDisks;

impl Disks for NoDisks {
    fn look(&mut self) -> Vec<Disk> {
        Vec::new()
    }

    fn open(&mut self, _disk: &Disk) -> Result<(), String> {
        Ok(())
    }

    fn close(&mut self, _disk: &Disk) {}
}
