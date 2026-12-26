use alloc::string::String;
use alloc::vec::Vec;

use nova_theme::TextStyle;

/// Misura i testi con lo stesso motore che poi li disegna.
pub trait TextMeasurer {
    /// Larghezza in pixel logici di una riga.
    fn width(&self, text: &str, style: TextStyle) -> f32;
}

/// Accorcia una riga con i puntini se supera `maximum`.
pub fn fit(measurer: &dyn TextMeasurer, text: &str, style: TextStyle, maximum: f32) -> String {
    if measurer.width(text, style) <= maximum {
        return text.into();
    }
    let ends: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    let shortened = |end: usize| {
        let mut candidate: String = text[..end].trim_end().into();
        candidate.push('…');
        candidate
    };
    // La larghezza cresce con la lunghezza: bastano poche misure anche per un testo lungo.
    let fitting = ends.partition_point(|end| measurer.width(&shortened(*end), style) <= maximum);
    let end = fitting.checked_sub(1).and_then(|last| ends.get(last));
    end.map(|end| shortened(*end)).unwrap_or_default()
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
