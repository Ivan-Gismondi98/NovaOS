//! Opzioni e nomi, scritti come per i comandi di GNU.

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};

use crate::Failure;

/// Lettera, nome lungo e se è seguita da un valore.
pub(crate) type Choice = (char, &'static str, bool);

#[derive(Debug, Default)]
pub(crate) struct Arguments {
    /// Nell'ordine in cui sono state scritte.
    options: Vec<(char, String)>,
    pub(crate) names: Vec<OsString>,
}

impl Arguments {
    pub(crate) fn parse(arguments: Vec<OsString>, choices: &[Choice]) -> Result<Self, Failure> {
        let mut found = Self::default();
        let mut arguments = VecDeque::from(arguments);
        while let Some(argument) = arguments.pop_front() {
            let text = argument.to_str().unwrap_or_default();
            if text == "--" {
                found.names.extend(arguments);
                break;
            }
            if let Some(long) = text.strip_prefix("--") {
                found.parse_long(long, choices, &mut arguments)?;
            } else if let Some(letters) = text.strip_prefix('-').filter(|rest| !rest.is_empty()) {
                found.parse_short(letters, choices, &mut arguments)?;
            } else {
                found.names.push(argument);
            }
        }
        Ok(found)
    }

    fn parse_long(
        &mut self,
        text: &str,
        choices: &[Choice],
        others: &mut VecDeque<OsString>,
    ) -> Result<(), Failure> {
        let (name, value) = match text.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (text, None),
        };
        let choice = choices.iter().find(|(_, long, _)| *long == name);
        let unknown = || usage(format!("opzione sconosciuta: --{name}"));
        let (letter, _, has_value) = choice.filter(|_| !name.is_empty()).ok_or_else(unknown)?;
        let value = match (has_value, value) {
            (true, Some(value)) => value,
            (true, None) => next(others, &format!("--{name}"))?,
            (false, None) => String::new(),
            (false, Some(_)) => return Err(usage(format!("--{name} non ha un valore"))),
        };
        self.options.push((*letter, value));
        Ok(())
    }

    fn parse_short(
        &mut self,
        letters: &str,
        choices: &[Choice],
        others: &mut VecDeque<OsString>,
    ) -> Result<(), Failure> {
        for (index, letter) in letters.char_indices() {
            let choice = choices.iter().find(|(short, ..)| *short == letter);
            let unknown = || usage(format!("opzione sconosciuta: -{letter}"));
            let (.., has_value) = choice.ok_or_else(unknown)?;
            if *has_value {
                let rest = &letters[index + letter.len_utf8()..];
                let value = match rest {
                    "" => next(others, &format!("-{letter}"))?,
                    rest => rest.to_owned(),
                };
                self.options.push((letter, value));
                return Ok(());
            }
            self.options.push((letter, String::new()));
        }
        Ok(())
    }

    pub(crate) fn has(&self, letter: char) -> bool {
        self.options.iter().any(|(option, _)| *option == letter)
    }

    /// Tra opzioni che si escludono vale l'ultima.
    pub(crate) fn last(&self, letters: &[char]) -> Option<char> {
        let mut options = self.options.iter().rev();
        options
            .find(|(option, _)| letters.contains(option))
            .map(|(option, _)| *option)
    }

    pub(crate) fn value(&self, letter: char) -> Option<&str> {
        let mut options = self.options.iter().rev();
        options
            .find(|(option, _)| *option == letter)
            .map(|(_, value)| &**value)
    }

    /// Almeno un nome.
    pub(crate) fn some_names(&self) -> Result<&[OsString], Failure> {
        if self.names.is_empty() {
            return Err(usage("manca il nome di un file"));
        }
        Ok(&self.names)
    }

    /// I nomi, o l'ingresso se non ce ne sono.
    pub(crate) fn names_or_input(&self) -> Vec<&OsStr> {
        if self.names.is_empty() {
            return vec![OsStr::new("-")];
        }
        self.names.iter().map(OsString::as_os_str).collect()
    }
}

fn next(others: &mut VecDeque<OsString>, option: &str) -> Result<String, Failure> {
    let value = others
        .pop_front()
        .and_then(|value| value.into_string().ok());
    value.ok_or_else(|| usage(format!("{option} chiede un valore")))
}

pub(crate) fn usage(text: impl Into<String>) -> Failure {
    Failure::Usage(text.into())
}
