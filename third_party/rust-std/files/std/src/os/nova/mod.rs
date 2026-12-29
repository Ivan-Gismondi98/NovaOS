//! Estensioni proprie di NOVA OS. **Provvisorie.**

#![stable(feature = "nova_services", since = "1.100.0")]

use nova_rt::ipc::Handle;

use crate::ffi::OsStr;
use crate::io;
use crate::num::NonZero;
use crate::path::Path;
use crate::process;
use crate::sys::{AsInnerMut, environment};

/// Consegna il canale verso un servizio ricevuto da chi ha avviato il programma, come numero di un
/// handle che ora appartiene al chiamante. La seconda richiesta dello stesso nome non trova nulla.
///
/// I programmi avviati da questo non lo ricevono.
#[stable(feature = "nova_services", since = "1.100.0")]
pub fn take_service(name: &str) -> Option<u64> {
    environment().services.lock().unwrap().remove(OsStr::new(name))
}

/// Rende accessibile in `path`, un percorso assoluto, la cartella raggiunta con `handle`, un canale con il
/// protocollo dei file che ora appartiene alla libreria. Serve per le cartelle che arrivano dopo l'avvio,
/// come quelle dei dischi esterni.
///
/// I programmi avviati da questo la ricevono come le altre: conviene toglierla quando non risponde più.
#[stable(feature = "nova_services", since = "1.100.0")]
pub fn attach_folder(path: impl AsRef<Path>, handle: u64) -> io::Result<()> {
    let handle = Handle::from_raw(handle).ok_or(io::ErrorKind::InvalidInput)?;
    crate::sys::fs::attach(path.as_ref(), handle)
}

/// Toglie una cartella da quelle accessibili a questo programma.
#[stable(feature = "nova_services", since = "1.100.0")]
pub fn detach_folder(path: impl AsRef<Path>) -> io::Result<()> {
    crate::sys::fs::detach(path.as_ref())
}

/// Restituisce al sistema la memoria libera che il programma tiene per usarla di nuovo.
#[stable(feature = "nova_services", since = "1.100.0")]
pub fn release_memory() {
    crate::sys::alloc::release();
}

/// Aggiunte a [`process::Command`].
#[stable(feature = "nova_services", since = "1.100.0")]
pub trait CommandExt {
    /// Concede al programma una cartella, che vedrà nel percorso assoluto `path`. `source` è una
    /// cartella accessibile a questo programma.
    ///
    /// Dalla prima chiamata il programma riceve soltanto le cartelle indicate così, invece di tutte
    /// quelle di questo.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn folder(
        &mut self,
        path: impl AsRef<Path>,
        source: impl AsRef<Path>,
        is_writable: bool,
    ) -> &mut process::Command;

    /// Non concede cartelle, tranne quelle indicate con [`Self::folder`].
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn no_folders(&mut self) -> &mut process::Command;

    /// Consegna al programma un canale verso un servizio, che troverà con [`take_service`]. `handle` è
    /// il numero di un handle, che da ora appartiene al comando; zero si ignora. Vale per un solo avvio.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn service(&mut self, name: &str, handle: u64) -> &mut process::Command;

    /// Consegna al programma, in quest'ordine, gli handle con cui chi lo avvia e i programmi di un livello di
    /// compatibilità si avvisano. Come per [`Self::service`], ora appartengono al comando e valgono per un solo avvio.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn signals(&mut self, handles: impl IntoIterator<Item = u64>) -> &mut process::Command;

    /// Il programma scrive ciò che produce, errori compresi, nel flusso `handle`, che da ora appartiene al comando. Serve a
    /// chi offre un terminale. Zero si ignora.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn writes_to(&mut self, handle: u64) -> io::Result<&mut process::Command>;

    /// Limita i thread esistenti nello stesso momento nel programma e in tutti quelli che avvierà. I
    /// limiti di questo programma valgono comunque. Quando il processore è conteso ricevono, tutti
    /// insieme, il tempo di un solo thread di questo programma.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn max_threads(&mut self, count: NonZero<u32>) -> &mut process::Command;

    /// Come [`Self::max_threads`], ma il programma può averli tutti in un solo processo, fino a 128. Senza, un processo
    /// ne ha al massimo 32.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn many_threads(&mut self, count: NonZero<u32>) -> &mut process::Command;

    /// Concede al programma e a quelli che avvierà fino a `bytes` di memoria, sottratti a questo finché
    /// non terminano. Se non ci sono ne concede meno, ma mai meno di quella predefinita.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn max_memory(&mut self, bytes: u64) -> &mut process::Command;

    /// Come [`Self::max_memory`], ma senza sottrarre nulla in anticipo: `bytes` è solo un limite, e ciò che il
    /// programma usa conta anche per questo. Se la memoria finisce, il programma non ne riceve altra.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn share_memory(&mut self, bytes: u64) -> &mut process::Command;

    /// Il programma lavora in secondo piano, con quelli che avvierà: se il processore è conteso ne riceve molto meno degli
    /// altri, e il profilo di sistema può limitarlo ancora.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn in_background(&mut self) -> &mut process::Command;

    /// Permette al programma di scegliere gli indirizzi della propria memoria e di ricevere da sé le
    /// chiamate di altri sistemi. Serve a chi esegue programmi scritti per quelli.
    #[stable(feature = "nova_services", since = "1.100.0")]
    fn can_place(&mut self) -> &mut process::Command;
}

#[stable(feature = "nova_services", since = "1.100.0")]
impl CommandExt for process::Command {
    fn folder(
        &mut self,
        path: impl AsRef<Path>,
        source: impl AsRef<Path>,
        is_writable: bool,
    ) -> &mut process::Command {
        self.as_inner_mut().folder(path.as_ref(), source.as_ref(), is_writable);
        self
    }

    fn no_folders(&mut self) -> &mut process::Command {
        self.as_inner_mut().no_folders();
        self
    }

    fn service(&mut self, name: &str, handle: u64) -> &mut process::Command {
        self.as_inner_mut().service(name, handle);
        self
    }

    fn signals(&mut self, handles: impl IntoIterator<Item = u64>) -> &mut process::Command {
        self.as_inner_mut().signals(handles);
        self
    }

    fn writes_to(&mut self, handle: u64) -> io::Result<&mut process::Command> {
        self.as_inner_mut().writes_to(handle)?;
        Ok(self)
    }

    fn max_threads(&mut self, count: NonZero<u32>) -> &mut process::Command {
        self.as_inner_mut().max_threads(count.get());
        self
    }

    fn many_threads(&mut self, count: NonZero<u32>) -> &mut process::Command {
        self.as_inner_mut().many_threads(count.get());
        self
    }

    fn max_memory(&mut self, bytes: u64) -> &mut process::Command {
        self.as_inner_mut().max_memory(bytes);
        self
    }

    fn share_memory(&mut self, bytes: u64) -> &mut process::Command {
        self.as_inner_mut().share_memory(bytes);
        self
    }

    fn in_background(&mut self) -> &mut process::Command {
        self.as_inner_mut().in_background();
        self
    }

    fn can_place(&mut self) -> &mut process::Command {
        self.as_inner_mut().can_place();
        self
    }
}
