//! Finestre che un programma chiede a `zenity`, con cui su Linux si sceglie un file quando manca un servizio apposito.

use alloc::string::String;
use alloc::vec::Vec;

/// Dove il programma trova `zenity`.
pub const DIALOGS_PATH: &[u8] = b"/usr/bin/zenity";

/// Che cosa deve scegliere l'utente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// Un file con una di queste estensioni, minuscole e senza punto. Nessuna: va bene ogni file.
    Open(Vec<String>),
    /// Dove creare un file, con il nome proposto.
    Save(String),
    /// Una cartella.
    Folder,
}

/// Tipi di file che un programma vuole mostrare.
#[derive(Debug, Default)]
pub struct Endings {
    list: Vec<String>,
    accepts_all: bool,
}

/// L'estensione in un modello, in minuscolo. Niente se il modello è di un altro tipo.
///
/// `*.[tT][xX][tT]` equivale a `*.txt`: è il modo di accettare anche le maiuscole.
#[must_use]
pub fn ending(pattern: &str) -> Option<String> {
    let mut rest = pattern.strip_prefix("*.")?;
    let mut ending = String::new();
    while let Some(letter) = rest.chars().next() {
        rest = &rest[letter.len_utf8()..];
        let letter = match letter {
            '*' | '?' => return None,
            '[' => {
                let (letters, others) = rest.split_once(']')?;
                rest = others;
                let mut letters = letters.chars();
                let (one, other) = (letters.next()?, letters.next()?);
                if letters.next().is_some() || !one.eq_ignore_ascii_case(&other) {
                    return None;
                }
                one
            }
            letter => letter,
        };
        ending.push(letter.to_ascii_lowercase());
    }
    Some(ending)
}

impl Endings {
    /// Aggiunge un modello, come `*.txt`. Quelli che NOVA OS non sa confrontare accettano ogni file.
    pub fn add(&mut self, pattern: &str) {
        let Some(ending) = ending(pattern) else {
            self.accepts_all = true;
            return;
        };
        if !self.list.contains(&ending) {
            self.list.push(ending);
        }
    }

    #[must_use]
    pub fn open(self) -> Dialog {
        Dialog::Open(if self.accepts_all {
            Vec::new()
        } else {
            self.list
        })
    }

    /// Con il nome proposto dal programma, a cui aggiunge l'estensione se manca. La cartella la sceglie l'utente.
    #[must_use]
    pub fn save(&self, name: &str) -> Dialog {
        let mut name = String::from(name.rsplit_once('/').map_or(name, |(_, name)| name));
        let is_complete = self.accepts_all
            || self.list.is_empty()
            || name.rsplit_once('.').is_some_and(|(_, ending)| {
                self.list.iter().any(|one| one.eq_ignore_ascii_case(ending))
            });
        if !is_complete && let Some(ending) = self.list.first() {
            name.push('.');
            name.push_str(ending);
        }
        Dialog::Save(name)
    }
}

impl Dialog {
    /// Dagli argomenti, compreso il nome del programma. `None` per ciò che NOVA OS non mostra, come i messaggi.
    #[must_use]
    pub fn parse(arguments: &[Vec<u8>]) -> Option<Self> {
        let mut arguments = arguments
            .iter()
            .skip(1)
            .map(|argument| str::from_utf8(argument).ok());
        let mut is_file = false;
        let mut is_saving = false;
        let mut is_folder = false;
        let mut name = "";
        let mut endings = Endings::default();
        while let Some(argument) = arguments.next() {
            let argument = argument?;
            let (option, value) = match argument.split_once('=') {
                Some((option, value)) => (option, Some(value)),
                None => (argument, None),
            };
            match option {
                "--file-selection" => is_file = true,
                "--save" => is_saving = true,
                "--directory" => is_folder = true,
                "--filename" => name = value.or_else(|| arguments.next().flatten())?,
                "--file-filter" => {
                    let filter = value.or_else(|| arguments.next().flatten())?;
                    let patterns = filter.rsplit_once('|').map_or(filter, |(_, all)| all);
                    for pattern in patterns.split_whitespace() {
                        endings.add(pattern);
                    }
                }
                "--title" if value.is_none() => drop(arguments.next()),
                // Con `--multiple` se ne sceglie comunque uno: chi lo chiede accetta anche quello.
                _ => {}
            }
        }
        is_file.then(|| {
            if is_folder {
                Dialog::Folder
            } else if is_saving {
                endings.save(name)
            } else {
                endings.open()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Option<Dialog> {
        let start = ["zenity", "--no-markup"].iter().chain(arguments);
        let arguments: Vec<_> = start.map(|text| text.as_bytes().to_vec()).collect();
        Dialog::parse(&arguments)
    }

    fn open(endings: &[&str]) -> Option<Dialog> {
        let endings = endings.iter().map(|ending| (*ending).into()).collect();
        Some(Dialog::Open(endings))
    }

    #[test]
    fn a_file_to_open_has_the_endings_of_every_filter() {
        assert_eq!(parse(&["--file-selection"]), open(&[]));
        let folder = parse(&["--file-selection", "--directory"]);
        assert_eq!(folder, Some(Dialog::Folder));
        let filters = [
            "--file-selection",
            "--file-filter",
            "Fogli | *.xlsx *.CSV",
            "--file-filter=Testo | *.txt *.csv",
        ];
        assert_eq!(parse(&filters), open(&["xlsx", "csv", "txt"]));
        let all = [&filters[..], &["--file-filter", "Tutti | *.*"]].concat();
        assert_eq!(parse(&all), open(&[]));
    }

    #[test]
    fn a_file_to_save_keeps_its_name_and_gets_an_ending() {
        let save = |name, filter| {
            let arguments = ["--file-selection", "--save", "--confirm-overwrite"];
            let rest = ["--file-filter", filter, "--filename", name];
            parse(&[&arguments[..], &rest].concat())
        };
        for (name, filter, expected) in [
            ("Conti.xlsx", "Fogli | *.xlsx", "Conti.xlsx"),
            ("Conti", "Fogli | *.xlsx *.ods", "Conti.xlsx"),
            ("Conti 1.2", "Fogli | *.xlsx", "Conti 1.2.xlsx"),
            ("/documenti/Conti.ODS", "Fogli | *.xlsx *.ods", "Conti.ODS"),
            ("Conti", "Tutti | *", "Conti"),
        ] {
            assert_eq!(save(name, filter), Some(Dialog::Save(expected.into())));
        }
    }

    #[test]
    fn other_windows_are_not_shown() {
        for arguments in [
            &["--question", "--text", "Vuoi?"][..],
            &["--directory"],
            &["--file-selection", "--filename"],
            &[],
        ] {
            assert_eq!(parse(arguments), None);
        }
        assert_eq!(Dialog::parse(&[]), None);
        // Il titolo può sembrare un'opzione.
        assert_eq!(parse(&["--file-selection", "--title", "--save"]), open(&[]));
    }

    #[test]
    fn an_ending_ignores_the_case() {
        assert_eq!(ending("*.TXT").as_deref(), Some("txt"));
        assert_eq!(ending("*.[tT]X[tT]").as_deref(), Some("txt"));
        assert_eq!(ending("*.tar.gz").as_deref(), Some("tar.gz"));
        for other in ["*", "*.*", "*.t?t", "*.[ab]", "*.[a", "*.[aAb]", "nota.txt"] {
            assert_eq!(ending(other), None, "{other}");
        }
    }
}
