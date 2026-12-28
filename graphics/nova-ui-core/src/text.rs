use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use nova_theme::TextStyle;

/// Misura i testi con lo stesso motore che poi li disegna.
pub trait TextMeasurer {
    /// Larghezza in pixel logici di una riga.
    fn width(&self, text: &str, style: TextStyle) -> f32;

    /// Distanza del cursore dal bordo sinistro del testo, quando si trova al byte `index`.
    fn caret(&self, text: &str, index: usize, style: TextStyle) -> f32 {
        self.width(&text[..index], style)
    }

    /// Posizione in byte più vicina a `place`, una distanza dal bordo sinistro del testo.
    fn position(&self, text: &str, place: f32, style: TextStyle) -> usize {
        let ends: Vec<usize> = text
            .char_indices()
            .map(|(index, character)| index + character.len_utf8())
            .collect();
        // Primo carattere che finisce dopo il punto: il cursore va dal lato più vicino.
        let index = ends.partition_point(|end| self.width(&text[..*end], style) <= place);
        let start = index.checked_sub(1).map_or(0, |previous| ends[previous]);
        ends.get(index).map_or(start, |end| {
            let left = self.width(&text[..start], style);
            let right = self.width(&text[..*end], style);
            if place - left > right - place {
                *end
            } else {
                start
            }
        })
    }

    /// Tratti occupati da una parte del testo, come distanze dal bordo sinistro. Sono più di uno
    /// quando la parte mescola le due direzioni di scrittura.
    fn spans(&self, text: &str, part: Range<usize>, style: TextStyle) -> Vec<Range<f32>> {
        if part.is_empty() {
            return Vec::new();
        }
        vec![self.caret(text, part.start, style)..self.caret(text, part.end, style)]
    }
}

/// Lettere ebraiche, arabe e degli altri alfabeti che si scrivono da destra a sinistra. Le cifre
/// arabe non contano: si leggono da sinistra.
fn is_right_to_left(character: char) -> bool {
    !matches!(character, '\u{660}'..='\u{669}' | '\u{6f0}'..='\u{6f9}')
        && matches!(character, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

/// Una parte del testo si scrive da destra a sinistra.
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(is_right_to_left)
}

/// Il testo si scrive da destra a sinistra. Lo decide la prima lettera, come nello standard
/// Unicode per i testi in due direzioni.
pub fn is_rtl(text: &str) -> bool {
    text.chars()
        .find(|character| is_right_to_left(*character) || character.is_alphabetic())
        .is_some_and(is_right_to_left)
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
