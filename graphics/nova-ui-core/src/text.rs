use alloc::string::String;
use alloc::vec::Vec;

use nova_theme::TextStyle;

/// Misura i testi con lo stesso motore che poi li disegna.
pub trait TextMeasurer {
    /// Larghezza in pixel logici di una riga.
    fn width(&self, text: &str, style: TextStyle) -> f32;
}

/// Accorcia una riga con i puntini se supera `maximum`.
pub(crate) fn fit(
    measurer: &dyn TextMeasurer,
    text: &str,
    style: TextStyle,
    maximum: f32,
) -> String {
    if measurer.width(text, style) <= maximum {
        return text.into();
    }
    let mut kept: Vec<char> = text.chars().collect();
    while kept.pop().is_some() {
        let mut candidate: String = kept.iter().collect::<String>().trim_end().into();
        candidate.push('…');
        if measurer.width(&candidate, style) <= maximum {
            return candidate;
        }
    }
    String::new()
}

/// Divide il testo in righe che entrano in `maximum`; una parola troppo lunga si accorcia.
pub(crate) fn wrap(
    measurer: &dyn TextMeasurer,
    text: &str,
    style: TextStyle,
    maximum: f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut candidate = line.clone();
            if !candidate.is_empty() {
                candidate.push(' ');
            }
            candidate.push_str(word);
            if measurer.width(&candidate, style) <= maximum {
                line = candidate;
            } else {
                if !line.is_empty() {
                    lines.push(line);
                }
                line = fit(measurer, word, style, maximum);
            }
        }
        lines.push(line);
    }
    lines
}
