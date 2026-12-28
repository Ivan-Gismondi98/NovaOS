//! Numeri scritti in parole: la voce legge male le cifre.

/// Cifre di un numero che si legge intero. Uno più lungo, o che comincia con zero, si legge una cifra per volta.
const MAX_DIGITS: usize = 6;

const UNITS: [&str; 20] = [
    "zero",
    "uno",
    "due",
    "tre",
    "quattro",
    "cinque",
    "sei",
    "sette",
    "otto",
    "nove",
    "dieci",
    "undici",
    "dodici",
    "tredici",
    "quattordici",
    "quindici",
    "sedici",
    "diciassette",
    "diciotto",
    "diciannove",
];
const TENS: [&str; 8] = [
    "venti",
    "trenta",
    "quaranta",
    "cinquanta",
    "sessanta",
    "settanta",
    "ottanta",
    "novanta",
];
/// Misure che seguono un numero.
const MEASURES: [(&str, &str); 4] = [
    ("KB", "kilobyte"),
    ("MB", "megabyte"),
    ("GB", "gigabyte"),
    ("TB", "terabyte"),
];

/// Sostituisce i numeri e i segni che li accompagnano: ore, date, percentuali e versioni.
pub(crate) fn spelled(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|character: char| character.is_ascii_digit()) {
        let (before, number) = rest.split_at(start);
        result.push_str(before);
        separate(&mut result);
        let end = number.find(|character: char| !character.is_ascii_digit());
        let (digits, after) = number.split_at(end.unwrap_or(number.len()));
        push(&mut result, digits);
        rest = sign(&mut result, after);
    }
    result.push_str(rest);
    result
}

/// Una lettera attaccata al numero diventa una parola a sé.
fn separate(result: &mut String) {
    if result.ends_with(char::is_alphanumeric) {
        result.push(' ');
    }
}

/// Legge ciò che segue un numero, e restituisce il resto del testo.
fn sign<'a>(result: &mut String, after: &'a str) -> &'a str {
    if let Some(rest) = after.strip_prefix('%') {
        result.push_str(" per cento");
        return rest;
    }
    for (short, name) in MEASURES {
        let rest = after
            .strip_prefix(' ')
            .and_then(|rest| rest.strip_prefix(short));
        if let Some(rest) = rest.filter(|rest| !rest.starts_with(char::is_alphanumeric)) {
            result.push(' ');
            result.push_str(name);
            return rest;
        }
    }
    let mut characters = after.chars();
    let (first, second) = (characters.next(), characters.next());
    if second.is_some_and(|character| character.is_ascii_digit()) {
        let word = match first {
            Some(':') => " e ",
            Some('.') => " punto ",
            Some('/') => " ",
            _ => return after,
        };
        result.push_str(word);
        return &after[1..];
    }
    if first.is_some_and(char::is_alphabetic) {
        result.push(' ');
    }
    after
}

fn push(result: &mut String, digits: &str) {
    let value = digits.parse().ok();
    match value
        .filter(|_| digits.len() <= MAX_DIGITS && (digits.len() == 1 || !digits.starts_with('0')))
    {
        Some(value) => result.push_str(&name(value)),
        None => {
            let names = digits.bytes().map(|digit| UNITS[usize::from(digit - b'0')]);
            result.push_str(&names.collect::<Vec<_>>().join(" "));
        }
    }
}

/// Numero fino a 999.999.
fn name(number: usize) -> String {
    let text = match number {
        0..20 => UNITS[number].to_owned(),
        20..100 => {
            let (ten, unit) = (TENS[number / 10 - 2], number % 10);
            match unit {
                0 => ten.to_owned(),
                // Ventuno, ventotto.
                1 | 8 => format!("{}{}", &ten[..ten.len() - 1], UNITS[unit]),
                _ => format!("{ten}{}", UNITS[unit]),
            }
        }
        100..1000 => compose(number, 100, "cento", "cento"),
        _ => compose(number, 1000, "mille", "mila"),
    };
    // L'accento va solo in fondo a un numero composto: ventitré, ma ventitremila.
    match text.strip_suffix("tre") {
        Some(start) if number > 3 && !text.ends_with("tré") => format!("{start}tré"),
        _ => text,
    }
}

fn compose(number: usize, size: usize, one: &str, many: &str) -> String {
    let (count, rest) = (number / size, number % size);
    let mut text = match count {
        1 => one.to_owned(),
        _ => format!("{}{many}", name(count).replace('é', "e")),
    };
    if rest > 0 {
        text += &name(rest);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_a_name() {
        for (number, expected) in [
            (0, "zero"),
            (3, "tre"),
            (17, "diciassette"),
            (21, "ventuno"),
            (23, "ventitré"),
            (28, "ventotto"),
            (80, "ottanta"),
            (100, "cento"),
            (103, "centotré"),
            (348, "trecentoquarantotto"),
            (1000, "mille"),
            (1999, "millenovecentonovantanove"),
            (2026, "duemilaventisei"),
            (23_003, "ventitremilatré"),
            (999_999, "novecentonovantanovemilanovecentonovantanove"),
        ] {
            assert_eq!(name(number), expected);
        }
    }

    #[test]
    fn numbers_are_read_in_their_context() {
        for (text, expected) in [
            ("Volume 50, muto", "Volume cinquanta, muto"),
            ("35%.", "trentacinque per cento."),
            ("Sono le 14:30.", "Sono le quattordici e trenta."),
            ("28/12/2026", "ventotto dodici duemilaventisei"),
            ("Versione 0.4.2.", "Versione zero punto quattro punto due."),
            (
                "1 virgola 5 GB liberi",
                "uno virgola cinque gigabyte liberi",
            ),
            ("5 GBit", "cinque GBit"),
            ("foto2b", "foto due b"),
            ("PIN 007", "PIN zero zero sette"),
            ("1234567", "uno due tre quattro cinque sei sette"),
            ("1, 2 e/o 3: fine", "uno, due e/o tre: fine"),
            ("senza cifre", "senza cifre"),
        ] {
            assert_eq!(spelled(text), expected);
        }
    }
}
