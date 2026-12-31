use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use nova_theme::TextStyle;
use unicode_linebreak::linebreaks;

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

/// Scritture che danno forme diverse agli stessi ideogrammi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Writing {
    Japanese,
    Korean,
    Traditional,
    #[default]
    Simplified,
}

impl Writing {
    /// Il codice di un ideogramma è lo stesso in ogni paese, e il testo dice il suo solo con le lettere che lo
    /// accompagnano: senza, si usa la forma cinese semplificata.
    pub fn of(text: impl Iterator<Item = char> + Clone) -> Self {
        let has = |range: core::ops::RangeInclusive<char>| text.clone().any(|c| range.contains(&c));
        if has('\u{3041}'..='\u{30ff}') {
            Self::Japanese
        } else if has('\u{ac00}'..='\u{d7a3}') || has('\u{1100}'..='\u{11ff}') {
            Self::Korean
        } else if has('\u{3105}'..='\u{312f}') {
            Self::Traditional
        } else {
            Self::Simplified
        }
    }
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

/// Ideogrammi e sillabe giapponesi, cinesi e taiwanesi: si scrivono senza spazi, e si va a capo quasi ovunque.
fn has_no_spaces(character: char) -> bool {
    matches!(character,
        '\u{2e80}'..='\u{2fdf}'
            | '\u{3005}'..='\u{3007}'
            | '\u{3041}'..='\u{312f}'
            | '\u{31a0}'..='\u{31bf}'
            | '\u{31f0}'..='\u{31ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{3ffff}')
}

/// Vero se il testo ha lettere cinesi, giapponesi o coreane, che i caratteri dell'interfaccia non hanno.
#[must_use]
pub fn has_east_asian(text: &str) -> bool {
    let is_wide_form =
        |character| matches!(character, '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ffef}');
    text.chars().any(|character| {
        has_no_spaces(character) || is_hangul(character) || is_wide_form(character)
    })
}

fn is_hangul(character: char) -> bool {
    matches!(character, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7a3}')
}

/// Punti in cui lo standard Unicode permette di andare a capo dentro una parola: mai prima di una virgola o di una
/// parentesi chiusa, mai dopo una aperta.
fn breaks(word: &str) -> Vec<usize> {
    linebreaks(word).map(|(place, _)| place).collect()
}

/// Divide in righe una parola senza spazi, a partire da quella già iniziata. Restituisce l'ultima, ancora da finire.
fn wrap_word(
    measurer: &dyn TextMeasurer,
    (mut line, mut word): (String, &str),
    style: TextStyle,
    maximum: f32,
    lines: &mut Vec<String>,
) -> String {
    loop {
        let places = breaks(word);
        let joined = |end: usize| format!("{line}{}", &word[..end]);
        // La larghezza cresce con la lunghezza: bastano poche misure.
        let count = places.partition_point(|end| measurer.width(&joined(*end), style) <= maximum);
        let end = count.checked_sub(1).map_or(0, |last| places[last]);
        if end == word.len() {
            return joined(end);
        }
        if end == 0 && line.trim_end().is_empty() {
            // Nemmeno il primo pezzo entra.
            return fit(measurer, word, style, maximum);
        }
        let full = joined(end);
        lines.push(full.trim_end().into());
        line.clear();
        word = &word[end..];
    }
}

/// Divide il testo in righe che entrano in `maximum`; una parola troppo lunga si accorcia. In giapponese e in cinese,
/// che non hanno spazi, si va a capo anche dentro ciò che qui sembra una parola; in coreano solo se da sola è più
/// larga della riga.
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
            } else if word.chars().any(has_no_spaces)
                || (word.chars().any(is_hangul) && measurer.width(word, style) > maximum)
            {
                if !line.is_empty() {
                    line.push(' ');
                }
                line = wrap_word(measurer, (line, word), style, maximum, &mut lines);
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
