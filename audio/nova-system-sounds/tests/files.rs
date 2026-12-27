//! Controlla i suoni del repository: file, impronte, formato e corrispondenza con il catalogo
//! originale, che non si modifica, e volume percepito.

#![expect(
    clippy::unwrap_used,
    reason = "anche le funzioni di supporto servono solo alle prove"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_system_sounds::{Catalog, Tier, Wave};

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
    let generic = catalog.sounds().iter().filter(|sound| sound.is_generic());
    assert_eq!(generic.count(), 4);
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
        let wave = Wave::parse(&data).unwrap();
        assert!(wave.frames() > 0, "{}", sound.file);
    }
}

/// Filtro di secondo grado: coefficienti dell'ingresso e dell'uscita.
type Filter = ([f64; 3], [f64; 2]);

/// I due filtri di ITU-R BS.1770 a 48 kHz: pesano le frequenze come l'orecchio.
const HEARING: [Filter; 2] = [
    (
        [
            1.535_124_859_586_97,
            -2.691_696_189_406_38,
            1.198_392_810_852_85,
        ],
        [-1.690_659_293_182_41, 0.732_480_774_215_85],
    ),
    (
        [1.0, -2.0, 1.0],
        [-1.990_047_454_833_98, 0.990_072_250_366_21],
    ),
];
/// Campioni in 400 ms.
const WINDOW: usize = 19_200;

/// Volume percepito, in LUFS, nei 400 ms in cui è più alto.
fn loudness(frames: &[[i16; 2]]) -> f64 {
    let mut power = vec![0.0; frames.len() + WINDOW];
    for channel in 0..2 {
        let mut state = [[0.0; 4]; HEARING.len()];
        for (index, total) in power.iter_mut().enumerate() {
            let mut value = frames
                .get(index)
                .map_or(0.0, |frame| f64::from(frame[channel]) / 32_768.0);
            for ((input, output), [x1, x2, y1, y2]) in HEARING.iter().zip(&mut state) {
                let result = input[0] * value + input[1] * *x1 + input[2] * *x2
                    - output[0] * *y1
                    - output[1] * *y2;
                (*x2, *x1, *y2, *y1) = (*x1, value, *y1, result);
                value = result;
            }
            *total += value * value;
        }
    }
    let (mut sum, mut highest) = (0.0, 0.0f64);
    for index in 0..power.len() {
        sum += power[index];
        if let Some(old) = index.checked_sub(WINDOW) {
            sum -= power[old];
        }
        highest = highest.max(sum);
    }
    10.0 * (highest / WINDOW as f64).log10() - 0.691
}

/// Livelli della decisione 0142.
fn target(id: &str) -> f64 {
    match id {
        "alimentazione.avvio" | "alimentazione.spegnimento" => -20.0,
        "notifiche.avviso"
        | "notifiche.errore"
        | "notifiche.fallita"
        | "dispositivi.non-riconosciuto"
        | "batteria.scarica"
        | "batteria.critica"
        | "file.backup-fallito"
        | "aggiornamenti.fallito" => -19.0,
        id if id.starts_with("interfaccia.") => -26.0,
        _ => -22.0,
    }
}

#[test]
fn sounds_are_as_loud_as_decided() {
    let text = text();
    for sound in Catalog::parse(&text).unwrap().sounds() {
        let data = fs::read(folder().join(sound.file)).unwrap();
        let wave = Wave::parse(&data).unwrap();
        let mut frames = Vec::new();
        for mut period in wave.periods() {
            sound.attenuation.apply(&mut period);
            frames.extend(period);
        }
        let difference = loudness(&frames) - target(sound.id);
        assert!(difference.abs() < 0.6, "{}: {difference:.1} dB", sound.id);
    }
}
