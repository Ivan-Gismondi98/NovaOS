//! Un servizio che conta le parole per le altre applicazioni. Non ha una finestra: parte con la prima che lo richiede.

use std::process::ExitCode;

use nova_app::service;

/// Quanti testi ha contato da quando è partito, per tutte le applicazioni insieme.
#[derive(Default)]
struct Words {
    texts: u64,
}

impl Words {
    /// Risponde a una domanda: il testo da contare. La risposta contiene due numeri, parole e testi contati finora.
    ///
    /// Chi scrive il servizio decide che cosa contengono domande e risposte, e controlla ciò che riceve: può chiedere
    /// qualsiasi applicazione che lo richiede. Se è sbagliato, qui la risposta è vuota.
    fn answer(&mut self, question: &[u8]) -> Vec<u8> {
        let Ok(text) = str::from_utf8(question) else {
            return Vec::new();
        };
        self.texts += 1;
        let words = text.split_whitespace().count();
        format!("{words} {}", self.texts).into()
    }
}

fn main() -> ExitCode {
    let mut words = Words::default();
    // `_client` è l'identificativo di chi chiede, garantito dal sistema: serve a un servizio che tratta ognuno in modo
    // diverso, per esempio perché conserva i suoi dati.
    let result = service::serve(|_client, question| words.answer(question));
    // Si arriva qui quando si chiude l'ultima applicazione che lo usava.
    match result {
        Ok(()) => {
            println!("Servizio finito. Testi contati: {}", words.texts);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_counted() {
        let mut words = Words::default();
        assert_eq!(words.answer(b"pane e latte\nuova\n"), b"4 1");
        assert_eq!(words.answer(b""), b"0 2");
        assert_eq!(words.answer(&[0xff]), b"");
    }
}
