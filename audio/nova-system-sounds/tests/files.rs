//! Controlla i suoni del repository: file, impronte, formato e corrispondenza con il catalogo
//! originale, che non si modifica.

#![expect(
    clippy::unwrap_used,
    reason = "anche le funzioni di supporto servono solo alle prove"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_system_sounds::{Catalog, Tier};

/// Formato del servizio audio: 48000 campioni al secondo, due canali, 16 bit.
const RATE: u32 = 48_000;
const FRAME: u32 = 4;
/// Durata di un suono, in secondi.
const MAX_SECONDS: u32 = 10;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn folder() -> PathBuf {
    root().join("assets/audio")
}

fn text() -> String {
    fs::read_to_string(folder().join("catalogo.txt")).unwrap()
}

/// Percorsi di tutti i file WAV sotto `folder`.
fn wav_files(folder: &Path, prefix: &str, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let path = format!("{prefix}{}", entry.file_name().to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            wav_files(&entry.path(), &format!("{path}/"), found);
        } else if path.ends_with(".wav") {
            found.insert(path);
        }
    }
}

/// File e stato iniziale di ogni voce del catalogo originale.
fn original() -> BTreeMap<String, bool> {
    let path = root().join("docs/audio/suoni/NOVA_SOUND_CATALOG.csv");
    let text = fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("file,event,category,default_enabled"));
    lines
        .map(|line| {
            let fields: Vec<_> = line.split(',').collect();
            let &[file, _, _, enabled] = fields.as_slice() else {
                panic!("riga non valida: {line}");
            };
            let file = file.strip_prefix("audio/").unwrap();
            assert!(matches!(enabled, "True" | "False"), "{line}");
            (file.to_owned(), enabled == "True")
        })
        .collect()
}

#[test]
fn every_file_is_in_the_catalog() {
    let text = text();
    let catalog = Catalog::parse(&text).unwrap();
    let listed: BTreeSet<_> = catalog
        .sounds()
        .iter()
        .map(|sound| sound.file.to_owned())
        .collect();
    let mut found = BTreeSet::new();
    wav_files(&folder(), "", &mut found);
    assert_eq!(listed, found);
    assert_eq!(found.len(), 40);
}

#[test]
fn initial_choices_match_the_original_catalog() {
    let text = text();
    let catalog = Catalog::parse(&text).unwrap();
    let standard: BTreeMap<_, _> = catalog
        .sounds()
        .iter()
        .map(|sound| (sound.file.to_owned(), sound.tier <= Tier::Standard))
        .collect();
    assert_eq!(standard, original());
    for sound in catalog.sounds() {
        if sound.file.starts_with("interface/") {
            assert_eq!(sound.tier, Tier::Complete, "{}", sound.id);
        }
    }
}

#[test]
fn files_are_unchanged() {
    let sums = fs::read_to_string(folder().join("SHA256SUMS")).unwrap();
    let listed: BTreeSet<_> = sums
        .lines()
        .map(|line| line.split_once("  ").unwrap().1.to_owned())
        .collect();
    let mut found = BTreeSet::new();
    wav_files(&folder(), "", &mut found);
    assert_eq!(listed, found);
    let output = Command::new("sha256sum")
        .args(["--check", "--strict", "--quiet", "SHA256SUMS"])
        .current_dir(folder())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn files_have_the_format_of_the_audio_service() {
    let text = text();
    for sound in Catalog::parse(&text).unwrap().sounds() {
        let data = fs::read(folder().join(sound.file)).unwrap();
        let (header, samples) = data.split_at(44);
        let length = u32::try_from(samples.len()).unwrap();
        let mut expected = Vec::new();
        expected.extend(b"RIFF");
        expected.extend((length + 36).to_le_bytes());
        expected.extend(b"WAVEfmt ");
        expected.extend(16_u32.to_le_bytes());
        // PCM, due canali.
        expected.extend([1, 0, 2, 0]);
        expected.extend(RATE.to_le_bytes());
        expected.extend((RATE * FRAME).to_le_bytes());
        // Byte per istante, bit per campione.
        expected.extend([4, 0, 16, 0]);
        expected.extend(b"data");
        expected.extend(length.to_le_bytes());
        assert_eq!(header, expected, "{}", sound.file);
        assert!(length > 0 && length.is_multiple_of(FRAME), "{}", sound.file);
        assert!(length <= MAX_SECONDS * RATE * FRAME, "{}", sound.file);
    }
}
