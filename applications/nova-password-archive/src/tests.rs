use super::*;

const PASSWORD: &str = "corretta è questa";
const FAST: Cost = Cost {
    memory: 64,
    passes: 1,
};

/// Numeri sempre diversi, ma uguali a ogni esecuzione.
fn numbers(seed: u8) -> impl FnMut(&mut [u8]) -> std::io::Result<()> {
    let mut state = u64::from(seed) + 1;
    move |bytes| {
        for byte in bytes {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = state as u8;
        }
        Ok(())
    }
}

fn recovery(seed: u8) -> RecoveryKey {
    RecoveryKey::generate(&mut numbers(seed)).unwrap()
}

fn entry(title: &str) -> Entry {
    let text = |text: &str| Text::new(text.into());
    Entry {
        title: text(title),
        site: text("https://esempio.it"),
        user: text("mario"),
        password: text("Segretissima-77"),
        notes: text("due righe\ncon è e 漢字"),
        changed: 1_800_000_000,
    }
}

fn archive() -> Archive {
    let mut archive = Archive::with_cost(PASSWORD, &recovery(1), &mut numbers(2), FAST).unwrap();
    archive.entries = vec![entry("Posta"), entry("Banca"), Entry::default()];
    archive
}

#[test]
fn both_keys_open_the_archive() {
    let archive = archive();
    let file = archive.write(&mut numbers(3)).unwrap();
    for opener in [Opener::Password(PASSWORD), Opener::Recovery(&recovery(1))] {
        let opened = Archive::open(&file, opener).unwrap();
        assert_eq!(opened.entries, archive.entries);
    }
    for opener in [
        Opener::Password("corretta è quest'altra"),
        Opener::Password(""),
        Opener::Recovery(&recovery(9)),
    ] {
        assert_eq!(Archive::open(&file, opener).unwrap_err(), Error::Key);
    }
}

#[test]
fn files_reveal_nothing_but_their_rounded_size() {
    let mut archive = archive();
    let file = archive.write(&mut numbers(3)).unwrap();
    for secret in ["Posta", "esempio", "mario", "Segretissima", "righe"] {
        let secret = secret.as_bytes();
        assert!(!file.windows(secret.len()).any(|part| part == secret));
    }
    archive.entries[0].password.push_str("molto più lunga");
    let longer = archive.write(&mut numbers(4)).unwrap();
    assert_eq!(file.len(), longer.len());
    // Lo stesso contenuto cambia aspetto ogni volta che si scrive.
    let again = archive.write(&mut numbers(5)).unwrap();
    let start = file.len() - 4096;
    assert!(longer[start..] != again[start..]);
}

#[test]
fn every_change_is_noticed() {
    let file = archive().write(&mut numbers(3)).unwrap();
    let recovery = recovery(1);
    let start = HEADER.len() + ID + 8 + SALT;
    for index in 0..file.len() {
        let mut changed = file.clone();
        changed[index] ^= 1;
        let outcome = Archive::open(&changed, Opener::Recovery(&recovery));
        // Costo, sale e chiave per la password non servono a chi usa quella di recupero.
        let is_unused = (HEADER.len() + ID..start + WRAPPED).contains(&index);
        assert!(is_unused || outcome.is_err(), "byte {index}");
    }
    for index in HEADER.len() + ID..start + WRAPPED {
        let mut changed = file.clone();
        changed[index] ^= 1;
        let outcome = Archive::open(&changed, Opener::Password(PASSWORD));
        assert!(outcome.is_err(), "byte {index}");
    }
    for length in 0..file.len() {
        let outcome = Archive::open(&file[..length], Opener::Recovery(&recovery));
        assert!(outcome.is_err(), "{length} byte");
    }
}

#[test]
fn parts_of_two_archives_do_not_mix() {
    let first = archive();
    let mut second = Archive::with_cost(PASSWORD, &recovery(1), &mut numbers(7), FAST).unwrap();
    second.entries = first.entries.clone();
    let (first, second) = (
        first.write(&mut numbers(3)).unwrap(),
        second.write(&mut numbers(4)).unwrap(),
    );
    let start = HEADER.len() + ID + 8 + SALT + 2 * WRAPPED;
    let mixed = [&first[..start], &second[start..]].concat();
    let outcome = Archive::open(&mixed, Opener::Password(PASSWORD));
    assert_eq!(outcome.unwrap_err(), Error::Damaged);
}

#[test]
fn old_keys_do_not_open_the_new_file() {
    let mut archive = archive();
    let old = archive.write(&mut numbers(3)).unwrap();
    let old_key = archive.key.clone();
    let password = "un'altra password";
    let kept = archive.change_keys("breve", &recovery(5), &mut numbers(6));
    assert_eq!(kept.unwrap_err(), Error::Short);
    archive
        .change_keys(password, &recovery(5), &mut numbers(6))
        .unwrap();
    assert!(archive.key != old_key);
    let new = archive.write(&mut numbers(7)).unwrap();
    for opener in [Opener::Password(PASSWORD), Opener::Recovery(&recovery(1))] {
        assert_eq!(Archive::open(&new, opener).unwrap_err(), Error::Key);
        assert_eq!(Archive::open(&old, opener).unwrap().entries.len(), 3);
    }
    for opener in [Opener::Password(password), Opener::Recovery(&recovery(5))] {
        assert_eq!(Archive::open(&new, opener).unwrap().entries.len(), 3);
    }
}

#[test]
fn a_missing_random_source_changes_nothing() {
    let broken = &mut |_: &mut [u8]| Err(std::io::ErrorKind::Other.into());
    let mut archive = archive();
    let key = archive.key.clone();
    assert_eq!(archive.write(broken).unwrap_err(), Error::Random);
    let outcome = archive.change_keys(PASSWORD, &recovery(5), broken);
    assert_eq!(outcome.unwrap_err(), Error::Random);
    assert!(archive.key == key);
}

#[test]
fn limits_are_respected() {
    let mut archive = archive();
    archive.entries = vec![Entry::default(); MAX_ENTRIES];
    let file = archive.write(&mut numbers(3)).unwrap();
    let opened = Archive::open(&file, Opener::Password(PASSWORD)).unwrap();
    assert_eq!(opened.entries.len(), MAX_ENTRIES);
    archive.entries.push(Entry::default());
    assert_eq!(archive.write(&mut numbers(3)).unwrap_err(), Error::Limit);
    archive.entries = vec![entry("Posta")];
    archive.entries[0].notes = Text::new("a".repeat(MAX_TEXT + 1));
    assert_eq!(archive.write(&mut numbers(3)).unwrap_err(), Error::Limit);
    archive.entries = Vec::new();
    let file = archive.write(&mut numbers(3)).unwrap();
    let opened = Archive::open(&file, Opener::Password(PASSWORD)).unwrap();
    assert!(opened.entries.is_empty());
}

#[test]
fn weak_or_huge_costs_are_refused() {
    let accepted = |memory, passes| Cost { memory, passes }.is_acceptable();
    assert!(accepted(Cost::NEW.memory, Cost::NEW.passes));
    assert!(!accepted(0, 3) && !accepted(u32::MAX, 3));
    assert!(!accepted(Cost::NEW.memory, 0) && !accepted(Cost::NEW.memory, 1000));
}

/// Il formato è fisso: un archivio scritto oggi si dovrà aprire anche in futuro.
#[test]
fn derived_keys_match_the_reference() {
    // Dall'implementazione di riferimento di Argon2, versione 1.3, tramite `argon2-cffi`.
    let key = crypto::from_password("password", b"somesalt16bytes!", Cost::NEW).unwrap();
    let text: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        text,
        "678206961efda2b782f42eae7ec22d5ee2d97ccbe4cd7d78ce0e39265f940fce"
    );
}
