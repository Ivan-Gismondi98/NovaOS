//! Richieste al portale per scegliere un file, versione 4 della sua interfaccia.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use nova_linux_abi::{Dialog, Endings, ending};

use crate::message::Message;
use crate::wire::{Reader, Writer};

pub(crate) const NAME: &str = "org.freedesktop.portal.Desktop";
pub(crate) const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
pub(crate) const REQUEST: &str = "org.freedesktop.portal.Request";
pub(crate) const VERSION: u32 = 4;
/// Percorso delle richieste, a cui segue il nome scelto dal programma. `1_1` è il programma stesso.
const REQUESTS: &str = "/org/freedesktop/portal/desktop/request/1_1/";
const MAX_TOKEN: usize = 128;
/// Un modello confronta il nome, l'altro il tipo, che NOVA OS non conosce.
const GLOB: u32 = 0;

/// Un gruppo di file tra cui scegliere, come «Documenti di Word»: nome e modelli.
#[derive(Clone, PartialEq, Eq)]
struct Filter {
    name: String,
    patterns: Vec<(u32, String)>,
}

impl Filter {
    fn read(reader: &mut Reader<'_>) -> Option<Self> {
        let name = String::from(reader.text()?);
        let mut patterns = Vec::new();
        reader.list(b'(', |reader| {
            let kind = reader.number()?;
            patterns.push((kind, String::from(reader.text()?)));
            Some(())
        })?;
        Some(Self { name, patterns })
    }

    fn accepts(&self, path: &str) -> bool {
        let path = path.to_ascii_lowercase();
        self.patterns.iter().any(|(kind, pattern)| {
            let ending = ending(pattern).filter(|_| *kind == GLOB);
            ending.is_some_and(|ending| {
                let start = path.strip_suffix(&*ending);
                start.is_some_and(|start| start.ends_with('.'))
            })
        })
    }
}

/// Che cosa chiede il programma.
pub(crate) struct Wish {
    /// Percorso con cui riceverà la risposta.
    pub(crate) path: String,
    /// `None` se NOVA OS non può mostrarlo.
    pub(crate) dialog: Option<Dialog>,
    pub(crate) filters: Filters,
}

/// I gruppi indicati dal programma, e per primo quello da proporre.
#[derive(Default)]
pub(crate) struct Filters(Vec<Filter>);

impl Filters {
    /// Dice quale corrisponde alla scelta dell'utente, o quello da proporre se nessuno corrisponde. La finestra di
    /// NOVA OS non li mostra, ma certi programmi ne ricavano il formato in cui salvare.
    pub(crate) fn write(&self, path: &str, body: &mut Writer) {
        let filter = self.0.iter().find(|filter| filter.accepts(path));
        let Some(filter) = filter.or(self.0.first()) else {
            return;
        };
        body.align(8);
        body.text("current_filter");
        body.signature("(sa(us))");
        body.align(8);
        body.text(&filter.name);
        body.list(b'(', |body| {
            for (kind, pattern) in &filter.patterns {
                body.align(8);
                body.number(*kind);
                body.text(pattern);
            }
        });
    }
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
        let mut filters = Vec::new();
        let mut current = None;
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
                    filters.push(Filter::read(reader)?);
                    Some(())
                })?,
                ("current_filter", "(sa(us))") => {
                    reader.align(8)?;
                    current = Some(Filter::read(reader)?);
                }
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
        // Se il nome proposto non ha un'estensione vale quella del gruppo da proporre.
        filters.splice(0..0, current);
        let mut endings = Endings::default();
        for (kind, pattern) in filters.iter().flat_map(|filter| &filter.patterns) {
            endings.add(if *kind == GLOB { pattern } else { "" });
        }
        let dialog = (!wants_folder).then(|| {
            if saves {
                endings.save(name)
            } else {
                endings.open()
            }
        });
        Some(Self {
            path,
            dialog,
            filters: Filters(filters),
        })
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
