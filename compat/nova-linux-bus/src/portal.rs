//! Richieste al portale per scegliere un file, versione 4 della sua interfaccia.

use alloc::string::String;
use core::fmt::Write;

use nova_linux_abi::{Dialog, Endings};

use crate::message::Message;
use crate::wire::Reader;

pub(crate) const NAME: &str = "org.freedesktop.portal.Desktop";
pub(crate) const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
pub(crate) const REQUEST: &str = "org.freedesktop.portal.Request";
pub(crate) const VERSION: u32 = 4;
/// Percorso delle richieste, a cui segue il nome scelto dal programma. `1_1` è il programma stesso.
const REQUESTS: &str = "/org/freedesktop/portal/desktop/request/1_1/";
const MAX_TOKEN: usize = 128;
/// Un modello confronta il nome, l'altro il tipo, che NOVA OS non conosce.
const GLOB: u32 = 0;

/// Che cosa chiede il programma.
pub(crate) struct Wish {
    /// Percorso con cui riceverà la risposta.
    pub(crate) path: String,
    /// `None` se NOVA OS non può mostrarlo.
    pub(crate) dialog: Option<Dialog>,
}

impl Wish {
    /// `None` se la richiesta è errata. `number` serve a chi non sceglie un nome.
    pub(crate) fn read(message: &Message<'_>, saves: bool, number: u32) -> Option<Self> {
        if message.signature != "ssa{sv}" {
            return None;
        }
        let mut reader = Reader::new(message.body);
        let _window = reader.text()?;
        let _title = reader.text()?;
        let mut endings = Endings::default();
        let mut name = "";
        let mut token = None;
        let mut wants_folder = false;
        reader.list(b'{', |reader| {
            let option = reader.text()?;
            let kind = reader.variant()?;
            match (option, kind) {
                ("handle_token", "s") => token = Some(reader.text()?),
                ("current_name", "s") => name = reader.text()?,
                ("directory", "b") => wants_folder = reader.number()? != 0,
                ("filters", "a(sa(us))") => reader.list(b'(', |reader| {
                    let _name = reader.text()?;
                    reader.list(b'(', |reader| {
                        let kind = reader.number()?;
                        let pattern = reader.text()?;
                        endings.add(if kind == GLOB { pattern } else { "" });
                        Some(())
                    })
                })?,
                // Con `multiple` se ne sceglie comunque uno: chi lo chiede accetta anche quello.
                _ => reader.skip(kind.as_bytes())?,
            }
            Some(())
        })?;
        let mut path = String::from(REQUESTS);
        match token {
            Some(token) => {
                let is_valid = (1..=MAX_TOKEN).contains(&token.len())
                    && (token.bytes()).all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
                is_valid.then(|| path.push_str(token))?;
            }
            None => write!(path, "t{number}").ok()?,
        }
        let dialog = (!wants_folder).then(|| {
            if saves {
                endings.save(name)
            } else {
                endings.open()
            }
        });
        Some(Self { path, dialog })
    }
}

/// Indirizzo di un file, dal suo percorso.
pub(crate) fn address(path: &str) -> String {
    let mut address = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            address.push(byte.into());
        } else {
            // Scrivere in una stringa non fallisce.
            let _ = write!(address, "%{byte:02X}");
        }
    }
    address
}
