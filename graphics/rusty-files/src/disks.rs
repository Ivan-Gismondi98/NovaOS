//! Dischi esterni.

use std::path::PathBuf;

/// Disco collegato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub name: String,
    pub path: PathBuf,
    /// Falso se si è scoperto che si può soltanto leggere.
    pub is_writable: bool,
}

/// Dischi esterni del sistema, o le loro veci nelle prove.
pub trait Disks {
    /// Quelli collegati.
    fn look(&mut self) -> Vec<Disk>;

    /// Rende leggibile la cartella di un disco. Va chiamata prima di ogni lettura: può aver smesso di rispondere.
    fn open(&mut self, disk: &Disk) -> Result<(), String>;

    /// Permette di modificare un disco, che di solito resta aperto in sola lettura: così si può togliere in ogni momento.
    fn change(&mut self, disk: &Disk) -> Result<(), String>;

    /// Rende permanenti le modifiche e torna alla sola lettura. Dopo, il disco si può togliere.
    fn save(&mut self, disk: &Disk) -> Result<(), String>;

    /// Vero, una volta sola, dopo che un disco è stato tolto prima di aver salvato tutto.
    fn has_lost_changes(&mut self) -> bool;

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

    fn change(&mut self, _disk: &Disk) -> Result<(), String> {
        Ok(())
    }

    fn save(&mut self, _disk: &Disk) -> Result<(), String> {
        Ok(())
    }

    fn has_lost_changes(&mut self) -> bool {
        false
    }

    fn close(&mut self, _disk: &Disk) {}
}
