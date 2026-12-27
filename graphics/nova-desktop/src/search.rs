//! Ricerca tra le applicazioni installate, senza rete e senza un indice.

use crate::Installed;

/// Posizioni delle applicazioni trovate, dalla più pertinente. Ogni parola deve comparire nel nome o nella
/// descrizione; accenti e maiuscole non contano.
#[must_use]
pub fn search(installed: &[Installed], text: &str) -> Vec<usize> {
    let text = fold(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u32, usize)> = installed
        .iter()
        .enumerate()
        .filter_map(|(index, application)| Some((distance(application, &words)?, index)))
        .collect();
    // A parità resta l'ordine alfabetico.
    found.sort_unstable();
    found.into_iter().map(|(_, index)| index).collect()
}

/// Più è piccola più l'applicazione è pertinente.
fn distance(application: &Installed, words: &[&str]) -> Option<u32> {
    let title = fold(&application.title);
    let detail = fold(&application.description);
    words
        .iter()
        .map(|word| {
            if title.starts_with(word) {
                Some(0)
            } else if title.split_whitespace().any(|part| part.starts_with(word)) {
                Some(1)
            } else if title.contains(word) {
                Some(2)
            } else {
                detail.contains(word).then_some(3)
            }
        })
        .sum()
}

/// Minuscole senza accenti, per le lingue europee con alfabeto latino.
fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        folded.push(match character {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ŗ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
            'ţ' | 'ť' | 'ț' => 't',
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            // Accento scritto a parte, dopo la sua lettera.
            '\u{300}'..='\u{36f}' => continue,
            other => other,
        });
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> Vec<Installed> {
        [
            ("Città", "Mappe e indirizzi"),
            ("Musica", "Ascolta la tua città"),
            ("Note di città", ""),
            ("Ricette", "Per cucinare"),
        ]
        .map(|(title, description)| Installed {
            name: title.to_lowercase(),
            title: title.into(),
            description: description.into(),
        })
        .into()
    }

    #[test]
    fn accents_and_case_do_not_matter() {
        for text in ["città", "CITTA", "citta\u{300}", " Citt "] {
            assert_eq!(search(&installed(), text), [0, 2, 1], "{text}");
        }
        assert_eq!(search(&installed(), "ricètte"), [3]);
    }

    #[test]
    fn every_word_must_match() {
        assert_eq!(search(&installed(), "citta note"), [2]);
        assert_eq!(search(&installed(), "citta cucinare"), []);
        assert_eq!(search(&installed(), "  "), []);
    }
}
