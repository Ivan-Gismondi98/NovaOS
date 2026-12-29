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
}

impl Dialog {
    /// Dagli argomenti, compreso il nome del programma. `None` per ciò che NOVA OS non mostra, come i messaggi e la
    /// scelta di una cartella.
    #[must_use]
    pub fn parse(arguments: &[Vec<u8>]) -> Option<Self> {
        let mut arguments = arguments
            .iter()
            .skip(1)
            .map(|argument| str::from_utf8(argument).ok());
        let mut is_file = false;
        let mut is_saving = false;
        let mut name = "";
        let mut endings = Vec::new();
        let mut accepts_all = false;
        while let Some(argument) = arguments.next() {
            let argument = argument?;
            let (option, value) = match argument.split_once('=') {
                Some((option, value)) => (option, Some(value)),
                None => (argument, None),
            };
            match option {
                "--file-selection" => is_file = true,
                "--save" => is_saving = true,
                "--directory" => return None,
                "--filename" => name = value.or_else(|| arguments.next().flatten())?,
                "--file-filter" => {
                    let filter = value.or_else(|| arguments.next().flatten())?;
                    let patterns = filter.rsplit_once('|').map_or(filter, |(_, all)| all);
                    for pattern in patterns.split_whitespace() {
                        match pattern.strip_prefix("*.") {
                            Some(ending) if !ending.contains('*') => {
                                let ending = ending.to_ascii_lowercase();
                                if !endings.contains(&ending) {
                                    endings.push(ending);
                                }
                            }
                            _ => accepts_all = true,
                        }
                    }
                }
                "--title" if value.is_none() => drop(arguments.next()),
                // Con `--multiple` se ne sceglie comunque uno: chi lo chiede accetta anche quello.
                _ => {}
            }
        }
        if !is_file {
            return None;
        }
        if !is_saving {
            if accepts_all {
                endings.clear();
            }
            return Some(Self::Open(endings));
        }
        // La cartella la sceglie l'utente.
        let mut name = String::from(name.rsplit_once('/').map_or(name, |(_, name)| name));
        let is_complete = accepts_all
            || endings.is_empty()
            || name.rsplit_once('.').is_some_and(|(_, ending)| {
                endings.iter().any(|one| one.eq_ignore_ascii_case(ending))
            });
        if !is_complete && let Some(ending) = endings.first() {
            name.push('.');
            name.push_str(ending);
        }
        Some(Self::Save(name))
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
            &["--file-selection", "--directory"],
            &["--file-selection", "--filename"],
            &[],
        ] {
            assert_eq!(parse(arguments), None);
        }
        assert_eq!(Dialog::parse(&[]), None);
        // Il titolo può sembrare un'opzione.
        assert_eq!(parse(&["--file-selection", "--title", "--save"]), open(&[]));
    }
}
