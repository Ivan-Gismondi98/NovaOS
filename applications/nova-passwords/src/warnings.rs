//! Avvisi su password deboli o riutilizzate. Non impediscono nulla: decide l'utente.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// Meno di [`SHORT`] caratteri.
    Short,
    /// È tra le più usate, anche con cifre o segni aggiunti alla fine.
    Common,
    /// Contiene il nome dell'utente o del sito.
    Personal,
    /// Per lo più ripetizioni o sequenze, come `aaaa` o `1234`.
    Predictable,
}

const SHORT: usize = 12;
/// Un nome più breve si trova per caso in molte password.
const MIN_NAME: usize = 4;

/// Radici delle password più usate, senza cifre e segni finali.
const COMMON: [&str; 26] = [
    "password",
    "passw0rd",
    "qwerty",
    "qwertyuiop",
    "azerty",
    "letmein",
    "welcome",
    "benvenuto",
    "admin",
    "administrator",
    "iloveyou",
    "tiamo",
    "amore",
    "dragon",
    "monkey",
    "football",
    "juventus",
    "sunshine",
    "princess",
    "master",
    "secret",
    "segreto",
    "ciao",
    "abc",
    "asdfghjkl",
    "login",
];

/// Controlla una password. `names` sono il nome dell'utente e quello del sito. Nessun avviso non significa
/// che sia sicura: può comunque comparire in un elenco di password sottratte.
#[must_use]
pub fn check(password: &str, names: &[&str]) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let lower = Zeroizing::new(password.to_lowercase());
    if password.chars().count() < SHORT {
        warnings.push(Warning::Short);
    }
    let root = lower.trim_end_matches(|character: char| !character.is_alphabetic());
    if COMMON.contains(&root) {
        warnings.push(Warning::Common);
    }
    let mut parts = names
        .iter()
        .flat_map(|name| name.split(['.', '@', ' ', '-', '_']));
    if parts.any(|part| part.chars().count() >= MIN_NAME && lower.contains(&part.to_lowercase())) {
        warnings.push(Warning::Personal);
    }
    if is_predictable(password) {
        warnings.push(Warning::Predictable);
    }
    warnings
}

/// Vero se almeno metà dei caratteri si ricava da quello precedente.
fn is_predictable(password: &str) -> bool {
    let codes = || password.chars().map(u32::from);
    let steps = codes().zip(codes().skip(1));
    let steps = steps.map(|(first, second)| i64::from(second) - i64::from(first));
    let (mut total, mut easy, mut previous) = (1, 0, None);
    for step in steps {
        // Il primo passo di una sequenza può essere un caso, i successivi no.
        easy += usize::from(step.abs() <= 1 && previous == Some(step));
        previous = Some(step);
        total += 1;
    }
    2 * easy >= total
}

/// Gruppi di posizioni con la stessa password, ognuno con almeno due elementi.
#[must_use]
pub fn reused<'a>(passwords: impl IntoIterator<Item = &'a str>) -> Vec<Vec<usize>> {
    let mut groups = BTreeMap::<&str, Vec<usize>>::new();
    for (position, password) in passwords.into_iter().enumerate() {
        groups.entry(password).or_default().push(position);
    }
    let mut groups: Vec<_> = groups
        .into_values()
        .filter(|group| group.len() > 1)
        .collect();
    // L'ordine non deve dire nulla sulle password.
    groups.sort();
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_passwords_are_reported() {
        let names = ["mario.rossi@example.it", "banca.example"];
        let check = |password| check(password, &names);
        assert_eq!(check("Password123!"), [Warning::Common]);
        assert_eq!(check("ciao"), [Warning::Short, Warning::Common]);
        assert_eq!(check("La-Banca-di-casa-7"), [Warning::Personal]);
        assert_eq!(check("xk7ROSSIq92mzz"), [Warning::Personal]);
        assert_eq!(check("aaaaaaaaaaaaaaaa"), [Warning::Predictable]);
        assert_eq!(check("1234567890abcdef"), [Warning::Predictable]);
        assert_eq!(check("fedcba987654321x"), [Warning::Predictable]);
        assert_eq!(check(""), [Warning::Short]);
        for good in [
            "v9#Tq2.mLw8!zRk4",
            "sedia nuvola treno lago",
            "perché così è lunga",
        ] {
            assert_eq!(check(good), [], "{good}");
        }
    }

    #[test]
    fn reuse_is_found() {
        let groups = reused(["z", "a", "b", "a", "z", "a"]);
        assert_eq!(groups, [[0, 4].to_vec(), [1, 3, 5].to_vec()]);
        assert!(reused(["a", "A", "b"]).is_empty());
    }
}
