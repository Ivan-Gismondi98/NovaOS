//! Dischi esterni.

use std::path::PathBuf;

use nova_volumes::Label;

/// Disco collegato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub name: String,
    pub path: PathBuf,
    /// Falso se si è scoperto che si può soltanto leggere.
    pub is_writable: bool,
    pub content: Content,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// File, nella cartella del disco.
    Files,
    /// Nulla che il sistema sappia leggere: la cartella non esiste.
    Unknown,
    /// Si sta preparando, e la cartella non esiste ancora.
    Preparing,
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

    /// **Cancella** un disco dal contenuto sconosciuto e lo rende usabile, un poco alla volta: quando ha finito
    /// [`Self::look`] non lo restituisce più, e al suo posto c'è un disco con i suoi file. Va chiamata dopo la
    /// conferma dell'utente.
    fn prepare(&mut self, disk: &Disk, label: &Label) -> Result<(), String>;

    /// Vero, una volta sola, dopo che un disco è stato tolto prima di aver salvato tutto.
    fn has_lost_changes(&mut self) -> bool;

    /// Apre in una finestra l'immagine a questo percorso, che parte dai documenti.
    fn show_picture(&mut self, _path: &str) -> Result<(), String> {
        Err("Le immagini non si possono aprire in questo momento.".into())
    }

    /// Ciò che l'utente vuole vedere, scelto altrove, una volta sola. È una pagina di `nova_app_protocol::FilesPage`.
    fn wanted_page(&mut self) -> Option<String> {
        None
    }

    /// Da attendere insieme agli eventi della finestra, per sapere quando chiamare [`Self::wanted_page`].
    #[cfg(target_os = "nova")]
    fn handle(&self) -> Option<&nova_rt::ipc::Handle> {
        None
    }

    /// Vero se è collegato un disco che RustyDisks sa controllare, anche se qui non si riesce a leggere.
    fn can_repair(&self) -> bool {
        false
    }

    /// Apre RustyDisks. I dischi devono essere già chiusi.
    fn repair(&mut self) -> Result<(), String> {
        Ok(())
    }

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

    fn prepare(&mut self, _disk: &Disk, _label: &Label) -> Result<(), String> {
        Ok(())
    }

    fn has_lost_changes(&mut self) -> bool {
        false
    }

    fn close(&mut self, _disk: &Disk) {}
}
