//! Suono degli scenari con una scheda audio: quello da registrare e il controllo di quello riprodotto.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use nova_audio_core::{Fade, Gain, Master, Mix, Placement};
use nova_audio_protocol::{Position, Tone};

use nova_linux_abi::{Samples, SoundFormat, SoundReader};
use nova_system_sounds::{Attenuation, Catalog, Wave};

use crate::volume::{self, SOUNDS};
use crate::{Error, natural_voice};

// Gli stessi valori sono in userland/nova-test-program, `sound.rs`: vanno cambiati insieme.
const PERIOD: u32 = 240;
/// Periodi di ogni brano riprodotto per intero.
const PIECES: [u32; 9] = [200, 7, 60, 100, 60, 60, 40, 20, 50];
/// Primo dei brani riprodotti insieme: il numero 4 solo a sinistra, il 5 solo a destra.
const TOGETHER: usize = 4;
/// Brano a volume 50, che il servizio riduce a un ottavo.
const QUIET: usize = 6;
/// Brano a cui è stato tolto il volume, con i canali scambiati: così non somiglia a parti degli altri.
const MUTED: u32 = 200;

/// Brano spostato a destra e con i toni cambiati, con i suoi periodi.
const ALTERED: (u32, u32) = (201, 40);

/// Brano che si abbassa mentre parla la voce: lo stesso valore di [`QUIET`].
const LOWERED: (u32, u32) = (202, 40);

const START_SOUND: &str = "boot/NOVA_Awakening.wav";
const GOODBYE_SOUND: &str = "shutdown/NOVA_Farewell.wav";
const CONNECTED_SOUND: &str = "system/devices/NOVA_Connect.wav";
const SYSTEM_SOUND: &str = "system/network/NOVA_Network_Lost.wav";
/// È anche tra i documenti dello scenario `scelta-file`.
const CUSTOM_SOUND: &str = "system/notifications/NOVA_Chime.wav";

/// Campioni del suono scelto dall'utente, scritti anche in userland/nova-permissions-test, `sounds.rs`.
const CUSTOM_FRAMES: u32 = 9600;

type Frame = [i16; 2];

fn frame(piece: u32, index: u32) -> Frame {
    let value = (index * 73 + piece * 9001) as i16 | 1;
    [value, value.wrapping_neg()]
}

/// Campioni da registrare: più di quanti la prova ne possa consumare.
const RECORDED: u32 = 48_000 * 120;
/// Byte prima dei campioni nel file scritto da QEMU.
const HEADER: usize = 44;

pub(crate) fn played(directory: &Path) -> PathBuf {
    directory.join("riprodotto.wav")
}

/// Come [`played`], per le cuffie USB dello scenario `audio-usb`.
pub(crate) fn played_by_headphones(directory: &Path, index: usize) -> PathBuf {
    directory.join(format!("cuffie{index}.wav"))
}

fn to_record(directory: &Path) -> PathBuf {
    directory.join("da-registrare.raw")
}

/// Configurazione della libreria ALSA, che QEMU usa per leggere un file al posto di un microfono. Così
/// la prova non usa mai le schede audio del computer.
pub(crate) fn configuration(directory: &Path) -> PathBuf {
    directory.join("alsa.conf")
}

/// Nome, nella configurazione, del dispositivo da usare.
pub(crate) const DEVICE: &str = "nova";

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let data: Vec<u8> = (0..RECORDED)
        .flat_map(|index| [index & 0x7fff, index >> 15])
        .flat_map(|sample| (sample as i16).to_le_bytes())
        .collect();
    let file = to_record(directory);
    fs::write(&file, data)?;
    let file = file
        .to_str()
        .filter(|path| !path.contains(['"', '\\']))
        .ok_or("il percorso della cartella temporanea contiene caratteri non utilizzabili")?;
    let configuration_text = format!(
        "pcm.{DEVICE} {{\n    type file\n    slave.pcm {{ type null }}\n    file \"/dev/null\"\n    \
         infile \"{file}\"\n    format raw\n}}\n"
    );
    fs::write(configuration(directory), configuration_text)?;
    Ok(())
}

/// Ogni brano deve essere uscito per intero e nell'ordine. Le pause tra due periodi non si vedono: QEMU
/// scrive solo ciò che viene suonato.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    find_pieces(&read_played(directory)?).map_err(Into::into)
}

/// Come [`check`], per una scheda che non si ferma mai: se un programma è in ritardo si sente una pausa, quindi
/// contano solo i campioni diversi dal silenzio.
pub(crate) fn check_continuous(directory: &Path) -> Result<(), Error> {
    let played = audible(read_played(directory)?);
    find_all(&played, audible).map_err(Into::into)
}

/// Nello scenario `audio-usb` ogni brano deve uscire per intero dal dispositivo previsto, e da nessun altro.
pub(crate) fn check_usb(directory: &Path) -> Result<(), Error> {
    let headphones = |index| played_by_headphones(directory, index);
    let outputs: [(&str, PathBuf, &[usize], Volume); 3] = [
        ("prime cuffie", headphones(0), &[0, 1, 2], as_headphones),
        ("altre cuffie", headphones(1), &[4, 4], as_headphones),
        ("computer", played(directory), &[3, 8, 5], |sample| sample),
    ];
    for (index, (name, path, expected, volume)) in outputs.into_iter().enumerate() {
        let played = audible(read_wave(&path)?);
        let mut rest = &played[..];
        let heard = |number| {
            let piece = piece(number);
            audible(piece.iter().map(|frame| frame.map(volume)).collect())
        };
        for number in expected {
            let found = find(rest, &heard(*number))
                .map_err(|found| format!("{name}, brano {number} incompleto: {found}"))?;
            rest = &rest[found.end..];
        }
        // I primi brani sono così lunghi da somigliare agli altri. Escono prima, quando il servizio non c'è ancora.
        for number in [3, 4, 5, 8]
            .into_iter()
            .filter(|number| index > 0 && !expected.contains(number))
        {
            if find(&played, &heard(number)).is_ok() {
                return Err(format!("{name}: si sente anche il brano {number}").into());
            }
        }
    }
    Ok(())
}

/// Nel sistema completo le cuffie USB sono l'unica uscita: vi si deve sentire il suono di una chiavetta collegata.
/// All'inizio può coprirlo quello precedente.
pub(crate) fn check_usb_system(directory: &Path) -> Result<(), Error> {
    check_connected(&played_by_headphones(directory, 0), as_headphones)
}

/// Lo stesso suono, da una scheda audio collegata a computer acceso.
pub(crate) fn check_hotplug(directory: &Path) -> Result<(), Error> {
    check_connected(&played(directory), |sample| sample)
}

fn check_connected(path: &Path, volume: Volume) -> Result<(), Error> {
    let played = audible(read_wave(path)?);
    let expected = read_asset(CONNECTED_SOUND)?;
    let expected = expected[expected.len() / 2..].iter();
    let expected = audible(expected.map(|frame| frame.map(volume)).collect());
    find(&played, &expected)
        .map_err(|found| format!("suono di una chiavetta interrotto: {found}"))?;
    Ok(())
}

type Volume = fn(i16) -> i16;

/// Le cuffie di QEMU arrivano a +8 dB, e per loro 0 dB sono 240 parti su 255. Il calcolo è lo stesso di QEMU.
fn as_headphones(sample: i16) -> i16 {
    const VOLUME: i64 = (1 << 32) * 240 / 255;
    (((i64::from(sample) << 16) * VOLUME) >> 48) as i16
}

fn audible(mut frames: Vec<Frame>) -> Vec<Frame> {
    frames.retain(|frame| *frame != [0; 2]);
    frames
}

fn read_played(directory: &Path) -> Result<Vec<Frame>, Error> {
    read_wave(&played(directory))
}

fn read_wave(path: &Path) -> Result<Vec<Frame>, Error> {
    decode(&fs::read(path)?)
}

fn decode(data: &[u8]) -> Result<Vec<Frame>, Error> {
    let samples = data.get(HEADER..).ok_or("suono assente")?;
    let frames = samples.as_chunks::<4>().0.iter();
    let frame = |&[a, b, c, d]: &[u8; 4]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])];
    Ok(frames.map(frame).collect())
}

/// Come [`check`], per i suoni di sistema chiesti da userland/nova-permissions-test, `sounds.rs`, e
/// per quelli di avvio e spegnimento: uno deve uscire per intero, con la sola correzione del catalogo, poi quello scelto dall'utente a volume 50, cioè un ottavo.
pub(crate) fn check_system(directory: &Path) -> Result<(), Error> {
    let played = read_played(directory)?;
    let start = find(&played, &read_asset(START_SOUND)?)
        .map_err(|found| format!("suono di avvio non riprodotto per intero: {found}"))?;
    // All'inizio può coprirlo in parte quello dell'uscita, ma si deve sentire fino in fondo.
    let goodbye = read_asset(GOODBYE_SOUND)?;
    let goodbye = &goodbye[goodbye.len() / 2..];
    let played = &played[start.end..];
    find(played, goodbye).map_err(|found| format!("suono di spegnimento interrotto: {found}"))?;
    let range = find(played, &read_asset(SYSTEM_SOUND)?)
        .map_err(|found| format!("suono di sistema non riprodotto per intero: {found}"))?;
    let custom: Vec<Frame> = (0..CUSTOM_FRAMES)
        .map(|index| (index * 97) as i16 | 1)
        .map(|value| [value / 8, value.wrapping_neg() / 8])
        .collect();
    find(&played[range.end..], &custom)
        .map_err(|found| format!("suono dell'utente non riprodotto per intero: {found}"))?;
    Ok(())
}

/// Il file di un registratore contiene ciò che ha sentito il microfono, e la scheda lo ha riprodotto per intero.
pub(crate) fn check_recorder(directory: &Path, file: &[u8]) -> Result<(), Error> {
    let recorded = decode(file)?;
    let number = |[low, high]: Frame| i32::from(high) << 15 | i32::from(low);
    // Chi registra può perdere dei periodi interi, ma non cambiare l'ordine o una parte di uno.
    let is_valid = recorded.windows(2).all(|pair| {
        let distance = number(pair[1]) - number(pair[0]);
        distance > 0 && distance % PERIOD as i32 == 1
    });
    if !is_valid || recorded.len() < 48_000 {
        let length = recorded.len();
        return Err(format!("registrazione errata, di {length} campioni").into());
    }
    let played = audible(read_played(directory)?);
    find(&played, &audible(recorded))
        .map_err(|found| format!("registrazione non riprodotta per intero: {found}"))?;
    Ok(())
}

/// Dopo quello dell'avvio un suono si interrompe con il servizio audio: i successivi devono uscire.
pub(crate) fn check_fault(directory: &Path) -> Result<(), Error> {
    let played = read_played(directory)?;
    let start = read_asset(START_SOUND)?;
    let first = find(&played, &start)
        .map_err(|found| format!("suono di avvio non riprodotto per intero: {found}"))?;
    let played = &played[first.end..];
    if find(played, &start).is_ok() {
        return Err("il servizio audio si è interrotto dopo il suono, non durante".into());
    }
    let next = find(played, &read_asset(SYSTEM_SOUND)?)
        .map_err(|found| format!("nessun suono dopo il riavvio dell'audio: {found}"))?;
    let goodbye = read_asset(GOODBYE_SOUND)?;
    find(&played[next.end..], &goodbye[goodbye.len() / 2..])
        .map_err(|found| format!("suono di spegnimento interrotto: {found}"))?;
    Ok(())
}

/// I brani di compat/nova-linux-test, `sound.rs`: il primo esce identico, gli altri convertiti dallo stesso codice.
pub(crate) fn check_linux(directory: &Path) -> Result<(), Error> {
    let first = (0..9600)
        .map(|index| (index * 73 + 5) as i16 | 1)
        .map(|value| [value, value.wrapping_neg()])
        .collect::<Vec<_>>();
    let second = (0..22_050).flat_map(|index| ((index * 211) as i16 / 2).to_le_bytes());
    let third = (0..4000).map(|index| (index * 3) as u8 / 2 + 64).collect();
    let converted = |format, data: Vec<u8>| {
        let mut frames = Vec::new();
        let mut reader = SoundReader::new(format);
        reader.read(&data, &mut frames);
        reader.finish(&mut frames);
        frames
    };
    let format = SoundFormat {
        samples: Samples::Short,
        is_stereo: false,
        rate: 44_100,
    };
    let played = audible(read_played(directory)?);
    let mut rest = &played[..];
    let third: Vec<Frame> = converted(SoundFormat::INITIAL, third);
    for (name, piece) in [
        ("primo", first.clone()),
        ("secondo", converted(format, second.collect())),
        ("terzo", third.clone()),
        // Gli stessi con l'interfaccia ALSA.
        ("quarto", third),
        ("quinto", first.clone()),
        // Con il protocollo di PulseAudio, su 16 bit e con la virgola.
        ("sesto", first.clone()),
        ("settimo", first),
    ] {
        let found = find(rest, &audible(piece))
            .map_err(|found| format!("{name} brano di Linux incompleto: {found}"))?;
        rest = &rest[found.end..];
    }
    Ok(())
}

/// Nello scenario `scelta-file` si ascolta un evento dopo averne sostituito il suono: il volume di quello scelto dall'utente non si corregge.
pub(crate) fn check_file_choice(directory: &Path) -> Result<(), Error> {
    let played = read_played(directory)?;
    find(&played, &read_frames(CUSTOM_SOUND, Attenuation::NONE)?)
        .map_err(|found| format!("suono scelto dall'utente non riprodotto: {found}"))?;
    if find(&played, &read_asset(SYSTEM_SOUND)?).is_ok() {
        return Err("riprodotto ancora il suono originale".into());
    }
    Ok(())
}

/// Nello scenario `impostazioni-suoni` il primo utente ne ascolta uno con i suoni di sistema a volume 50, cioè un
/// ottavo, il secondo un altro con tutto il computer a volume 50. Quest'ultimo lo ascolta anche dalla
/// seconda scheda: se uscisse dalla prima si troverebbe due volte. Il terzo spegne il computer in silenzio.
pub(crate) fn check_settings(directory: &Path) -> Result<(), Error> {
    let played = read_played(directory)?;
    let quiet = |sound| -> Result<Vec<Frame>, Error> {
        let sound = read_asset(sound)?;
        let frames = sound.iter();
        Ok(frames.map(|frame| frame.map(|sample| sample / 8)).collect())
    };
    let first = find(&played, &quiet(SYSTEM_SOUND)?)
        .map_err(|found| format!("suono di sistema a volume 50 non riprodotto: {found}"))?;
    let played = &played[first.end..];
    let second = find(played, &quiet(CONNECTED_SOUND)?)
        .map_err(|found| format!("suono con il computer a volume 50 non riprodotto: {found}"))?;
    let is_audible = |frame: &Frame| *frame != [0; 2];
    if let Some(place) = played[second.end..].iter().position(is_audible) {
        return Err(format!("un suono in silenzio, {place} campioni dopo l'ultimo").into());
    }
    Ok(())
}

/// Suoni dello scenario `suoni-scrivania`, nell'ordine in cui devono uscire per intero.
const DESKTOP_SOUNDS: [&str; 11] = [
    "interface/NOVA_Window_Open.wav",
    "system/notifications/NOVA_Complete.wav",
    "system/files/NOVA_Recycle.wav",
    "system/notifications/NOVA_Confirm.wav",
    "system/files/NOVA_Empty_Recycle.wav",
    "interface/NOVA_Menu_Open.wav",
    "interface/NOVA_Window_Maximize.wav",
    "interface/NOVA_Window_Close.wav",
    "interface/NOVA_Volume_Change.wav",
    "system/notifications/NOVA_Chime.wav",
    "system/notifications/NOVA_Warning.wav",
];

pub(crate) fn check_desktop(directory: &Path) -> Result<(), Error> {
    check_order(directory, &DESKTOP_SOUNDS)
}

/// Il computer si sospende due volte: ogni suono esce per intero, e quelli del blocco e della rete non vi si sovrappongono.
pub(crate) fn check_suspension(directory: &Path) -> Result<(), Error> {
    let sounds = [
        "system/session/NOVA_Sleep.wav",
        "system/session/NOVA_Wake.wav",
    ];
    check_order(directory, &[sounds, sounds].concat())?;
    // La scheda di rete riparte a ogni risveglio, ma il cavo è sempre collegato.
    let lost = read_asset("system/network/NOVA_Network_Lost.wav")?;
    if find(&read_played(directory)?, &lost).is_ok() {
        return Err("dopo il risveglio si sente che la rete è stata persa".into());
    }
    Ok(())
}

/// I suoni escono per intero, uno dopo l'altro.
fn check_order(directory: &Path, sounds: &[&str]) -> Result<(), Error> {
    let played = read_played(directory)?;
    let mut played = &played[..];
    for sound in sounds {
        let range = find(played, &read_asset(sound)?)
            .map_err(|found| format!("{sound} non riprodotto per intero: {found}"))?;
        played = &played[range.end..];
    }
    Ok(())
}

/// Frasi che lo scenario `voce` lascia finire, nell'ordine. Le compone il toolkit: cambiano con le finestre di
/// `graphics/nova-desktop-test`, `examples/scrivania/main.rs`.
pub(crate) const PHRASES: [&str; 3] = [
    "Applicazioni, menu. Cerca, campo di testo",
    "Titolo, campo di testo",
    "Schermo bloccato, finestra di dialogo. mario. Lo schermo è bloccato. Password. Password, campo protetto",
];
/// Differenza ammessa: seni e coseni calcolati su Linux e su NOVA OS possono non essere identici.
const VOICE_TOLERANCE: u16 = 4;

/// La voce deve dire per intero le frasi indicate, come su Linux.
pub(crate) fn check_voice(directory: &Path, phrases: &[&str]) -> Result<(), Error> {
    let played = read_played(directory)?;
    let mut played = &played[..];
    let data = directory.join("dati-voce");
    let data = data.to_str().ok_or("percorso temporaneo non valido")?;
    volume::voice_example("dati", &[data])?;
    for (number, phrase) in phrases.iter().enumerate() {
        let path = directory.join(format!("frase-{number}.raw"));
        let output = path.to_str().ok_or("percorso temporaneo non valido")?;
        volume::voice_example("frase", &[data, output, phrase])?;
        let samples = fs::read(&path)?;
        let samples = samples.as_chunks::<2>().0.iter();
        let expected: Vec<Near> = samples
            .map(|sample| Near([i16::from_le_bytes(*sample); 2]))
            .collect();
        let near: Vec<Near> = played.iter().copied().map(Near).collect();
        let range = find(&near, &expected)
            .map_err(|found| format!("«{phrase}» non detta per intero: {found}"))?;
        played = &played[range.end..];
    }
    Ok(())
}

/// Frase che lo scenario `voce-naturale` lascia finire.
const NATURAL_PHRASE: &str = PHRASES[1];

/// Somiglianza richiesta, dove 1 è lo stesso suono. Le funzioni matematiche di Linux e di NOVA OS arrotondano in modo
/// diverso, e il modello parte ogni volta da ciò che ha già detto: i campioni non sono identici.
const NATURAL_LIKENESS: f64 = 0.95;
/// Campioni con cui si trova l'inizio della frase.
const PROBE: usize = 1920;

/// La voce naturale deve dire una frase per intero e senza pause, come su Linux.
pub(crate) fn check_natural_voice(directory: &Path) -> Result<(), Error> {
    let path = directory.join("frase-naturale.raw");
    natural_voice::say(NATURAL_PHRASE, &path)?;
    let samples = fs::read(&path)?;
    let samples = samples.as_chunks::<2>().0.iter();
    let expected: Vec<i16> = samples.map(|sample| i16::from_le_bytes(*sample)).collect();
    let played = read_played(directory)?;
    let likeness = natural_likeness(&played, &expected);
    println!("«{NATURAL_PHRASE}»: somiglianza {likeness:.3}");
    if likeness < NATURAL_LIKENESS {
        return Err(format!(
            "«{NATURAL_PHRASE}» non detta per intero: somiglianza {likeness:.3}, minima {NATURAL_LIKENESS}"
        )
        .into());
    }
    Ok(())
}

/// Quanto somiglia a `expected` la parte di `played` che gli somiglia di più. La voce naturale ha metà dei campioni al
/// secondo della scheda audio: quelli in mezzo li calcola la conversione.
fn natural_likeness(played: &[Frame], expected: &[i16]) -> f64 {
    let loudness = |part: &[i16]| {
        part.iter()
            .map(|&sample| i64::from(sample).pow(2))
            .sum::<i64>()
    };
    let parts = expected.as_chunks::<PROBE>().0.iter().enumerate();
    let Some((number, probe)) = parts.max_by_key(|(_, part)| loudness(part.as_slice())) else {
        return 0.0;
    };
    let whole = [0, 1].map(|start| {
        let frames = played.iter().skip(start).step_by(2);
        let samples: Vec<i16> = frames.map(|frame| frame[0]).collect();
        let place = samples
            .windows(PROBE)
            .map(|part| likeness(part, probe))
            .enumerate()
            .max_by(|one, other| one.1.total_cmp(&other.1));
        let start = place.and_then(|(place, _)| place.checked_sub(number * PROBE));
        start
            .and_then(|start| samples.get(start..start + expected.len()))
            .map_or(0.0, |part| likeness(part, expected))
    });
    whole[0].max(whole[1])
}

/// Somiglianza tra due suoni della stessa durata, da -1 a 1. Un volume diverso non conta.
fn likeness(one: &[i16], other: &[i16]) -> f64 {
    let (mut product, mut first, mut second) = (0, 0, 0);
    for (&one, &other) in one.iter().zip(other) {
        let (one, other) = (i64::from(one), i64::from(other));
        product += one * other;
        first += one * one;
        second += other * other;
    }
    if first == 0 || second == 0 {
        return 0.0;
    }
    product as f64 / (first as f64 * second as f64).sqrt()
}

/// Campione uguale a un altro se la differenza è di pochi valori su 65.536.
struct Near(Frame);

impl PartialEq for Near {
    fn eq(&self, other: &Self) -> bool {
        let pairs = self.0.iter().zip(other.0);
        pairs
            .map(|(one, other)| one.abs_diff(other))
            .all(|difference| difference <= VOICE_TOLERANCE)
    }
}

/// Oscillazioni al secondo delle note di `colori.webm`, una al secondo. Vedere `browser/nova-media`, `tests/prova.rs`.
const NOTES: [usize; 4] = [400, 800, 1600, 3200];

/// Il suono di un video deve uscire per intero e senza pause: quattro note di un secondo.
pub(crate) fn check_video(directory: &Path) -> Result<(), Error> {
    // Un cinquantesimo di secondo: la nota più bassa vi risale 8 volte.
    const PART: usize = 960;
    let played = read_played(directory)?;
    let notes: Vec<Option<usize>> = played
        .as_chunks::<PART>()
        .0
        .iter()
        .map(|part| {
            let ups = part.windows(2);
            let ups = ups.filter(|pair| pair[0][0] < 0 && pair[1][0] >= 0).count();
            NOTES.iter().position(|note| ups.abs_diff(note / 50) <= 1)
        })
        .collect();
    // Il video è l'ultimo suono: prima c'è quello di avvio, che ha note simili.
    let last = notes.iter().rposition(|note| *note == Some(3));
    let end = last.map_or(0, |last| last + 1);
    let notes = &notes[end.saturating_sub(200)..end];
    let counts =
        [0, 1, 2, 3].map(|note| notes.iter().filter(|other| **other == Some(note)).count());
    // Nella parte in cui cambia la nota non si riconosce nessuna delle due.
    let is_sorted = notes.iter().flatten().is_sorted();
    if counts.iter().all(|count| (48..=51).contains(count)) && is_sorted {
        return Ok(());
    }
    // Che cosa si è sentito, e per quante parti: `-` è il silenzio, o un passaggio.
    let heard: Vec<String> = notes
        .chunk_by(|a, b| a == b)
        .map(|run| {
            let name = run[0].map_or("-".into(), |note| NOTES[note].to_string());
            format!("{name}:{}", run.len())
        })
        .collect();
    Err(format!(
        "suono del video: note di {counts:?} parti su 50: {}",
        heard.join(" ")
    )
    .into())
}

/// Il film che Brave mostra ha una nota sola, un la: si deve sentire per almeno un secondo. In emulazione si interrompe,
/// quindi conta quante volte al secondo il suono sale sopra lo zero in ogni decimo.
pub(crate) fn check_film(directory: &Path) -> Result<(), Error> {
    const TENTH: usize = 4800;
    let frames = read_played(directory)?;
    let is_note = |part: &&[Frame]| {
        let rises = part
            .windows(2)
            .filter(|pair| pair[0][0] < 0 && pair[1][0] >= 0);
        (43..=45).contains(&rises.count())
    };
    let count = frames.chunks(TENTH).filter(is_note).count();
    if count < 10 {
        return Err(format!("nota del film per {count} decimi di secondo").into());
    }
    Ok(())
}

/// Dalla scheda audio non deve uscire nulla.
pub(crate) fn check_silence(directory: &Path) -> Result<(), Error> {
    let played = fs::read(played(directory))?;
    let samples = played.get(HEADER..).unwrap_or_default();
    if samples.iter().any(|byte| *byte != 0) {
        return Err("un suono non richiesto".into());
    }
    Ok(())
}

fn sound_assets() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.join(SOUNDS)
}

/// Campioni di un suono di sistema, con la correzione del volume scritta nel catalogo.
fn read_asset(path: &str) -> Result<Vec<Frame>, Error> {
    let catalog = fs::read_to_string(sound_assets().join("catalogo.txt"))?;
    let catalog = Catalog::parse(&catalog).map_err(|error| format!("catalogo: {error:?}"))?;
    let mut sounds = catalog.sounds().iter();
    let sound = sounds
        .find(|sound| sound.file == path)
        .ok_or_else(|| format!("{path} non è nel catalogo"))?;
    read_frames(path, sound.attenuation)
}

fn read_frames(path: &str, attenuation: Attenuation) -> Result<Vec<Frame>, Error> {
    let file = fs::read(sound_assets().join(path))?;
    let wave = Wave::parse(&file).map_err(|error| format!("{path}: {error:?}"))?;
    let periods = wave.periods().map(|mut period| {
        attenuation.apply(&mut period);
        period
    });
    Ok(periods.flatten().collect())
}

/// Campioni attesi di un brano.
fn piece(number: usize) -> Vec<Frame> {
    let volume = if number == QUIET { 8 } else { 1 };
    (0..PIECES[number] * PERIOD)
        .map(|index| frame(number as u32, index).map(|sample| sample / volume))
        .collect()
}

fn muted_period() -> Vec<Frame> {
    let frames = (0..PERIOD).map(|index| frame(MUTED, index));
    frames.map(|[left, right]| [right, left]).collect()
}

fn lowered() -> Vec<Frame> {
    let (piece, count) = LOWERED;
    let frames = (0..count * PERIOD).map(|index| frame(piece, index));
    frames.map(|frame| frame.map(|sample| sample / 8)).collect()
}

/// Il servizio usa lo stesso codice: qui si controlla che lo applichi una volta sola, senza perdere nulla
/// da un periodo all'altro.
fn altered() -> Option<Vec<Frame>> {
    let position = Position::new(60)?;
    let tone = Tone::new(3, -12)?;
    let steady = Fade::new(Gain::FULL, Gain::FULL);
    let mut placement = Placement::default();
    let mut master = Master::default();
    let (piece, count) = ALTERED;
    let periods = (0..count).map(|number| {
        let sound = core::array::from_fn(|index| {
            frame(piece, number * PERIOD + index as u32).map(|sample| sample / 4)
        });
        let mut mix = Mix::default();
        mix.add(&placement.apply(&sound, position), steady);
        mix.finish(steady, tone, &mut master)
    });
    Some(periods.flatten().collect())
}

fn find_pieces(frames: &[Frame]) -> Result<(), String> {
    find_all(frames, |piece| piece)
}

/// `prepare` si applica a ogni brano prima di cercarlo.
fn find_all(mut frames: &[Frame], prepare: fn(Vec<Frame>) -> Vec<Frame>) -> Result<(), String> {
    let muted = muted_period();
    if find(frames, &muted).is_ok() {
        return Err("il brano senza volume si sente".into());
    }
    let altered = prepare(altered().ok_or("effetti non validi")?);
    find(frames, &altered).map_err(|found| format!("effetti diversi dal previsto: {found}"))?;
    find(frames, &prepare(lowered()))
        .map_err(|found| format!("suono non abbassato per la voce: {found}"))?;
    for number in 0..PIECES.len() {
        let missing =
            |found| format!("il brano {number} non è stato riprodotto per intero: {found}");
        let end = if number == TOGETHER {
            find_together(frames).map_err(missing)?
        } else if number == TOGETHER + 1 {
            continue;
        } else {
            find(frames, &prepare(piece(number))).map_err(missing)?.end
        };
        frames = &frames[end..];
    }
    Ok(())
}

/// Trova `expected` tra i campioni riprodotti. L'errore dice quanto ne è uscito prima della differenza,
/// per aiutare a capire il motivo.
fn find<T: PartialEq>(played: &[T], expected: &[T]) -> Result<Range<usize>, String> {
    let mut longest = 0;
    for start in 0..played.len() {
        let pairs = played[start..].iter().zip(expected);
        let count = pairs.take_while(|(found, wanted)| found == wanted).count();
        if count == expected.len() {
            return Ok(start..start + count);
        }
        longest = longest.max(count);
    }
    Err(format!("{longest} campioni su {}", expected.len()))
}

/// Cerca i due brani riprodotti insieme, ciascuno sul proprio canale. Se un programma è in ritardo il
/// suo canale tace mentre l'altro continua: il silenzio non conta. Restituisce la fine di entrambi.
fn find_together(frames: &[Frame]) -> Result<usize, String> {
    let mut ranges = Vec::new();
    for side in 0..2 {
        let (places, samples): (Vec<_>, Vec<_>) = frames
            .iter()
            .enumerate()
            .filter(|(_, frame)| frame[side] != 0)
            .map(|(place, frame)| (place, frame[side]))
            .unzip();
        let expected = piece(TOGETHER + side);
        let expected: Vec<_> = expected.iter().map(|frame| frame[side]).collect();
        let found = find(&samples, &expected)?;
        ranges.push(places[found.start]..places[found.end - 1] + 1);
    }
    let start = ranges[0].start.max(ranges[1].start);
    let end = ranges[0].end.min(ranges[1].end);
    if end.saturating_sub(start) < piece(TOGETHER).len() / 2 {
        return Err("i due suoni non sono usciti insieme".into());
    }
    Ok(ranges[0].end.max(ranges[1].end))
}

#[cfg(test)]
mod tests {
    use std::iter;

    use super::*;

    /// I due brani insieme sono sfasati di un periodo.
    fn pieces() -> Vec<Frame> {
        let mut frames = vec![[0; 2]; 100];
        for number in 0..PIECES.len() {
            let next = piece(number);
            if number == TOGETHER {
                let other = piece(number + 1);
                let delay = PERIOD as usize;
                frames.extend((0..next.len() + delay).map(|index| {
                    let left = next.get(index).map_or(0, |frame| frame[0]);
                    let right = index.checked_sub(delay).and_then(|index| other.get(index));
                    [left, right.map_or(0, |frame| frame[1])]
                }));
            } else if number != TOGETHER + 1 {
                frames.extend(next);
            }
            frames.extend([[0; 2]; 50]);
        }
        frames.extend(altered().unwrap());
        frames.extend(lowered());
        frames
    }

    #[test]
    fn whole_pieces_are_found() {
        assert_eq!(find_pieces(&pieces()), Ok(()));
    }

    #[test]
    fn a_natural_phrase_may_differ_slightly_but_not_stop() {
        let expected: Vec<i16> = (0..PROBE as i32 * 4)
            .map(|index| (index * index % 7919) as i16 - 3959)
            .collect();
        let play = |phrase: &[i16]| -> Vec<Frame> {
            let frames = phrase.iter().flat_map(|&sample| [[sample + 9; 2], [0; 2]]);
            iter::repeat_n([0; 2], 101).chain(frames).collect()
        };
        assert!(natural_likeness(&play(&expected), &expected) > 0.99);

        let (first, rest) = expected.split_at(PROBE);
        let paused = [first, &[0; 500], rest, &[0; 500]].concat();
        assert!(natural_likeness(&play(&paused), &expected) < NATURAL_LIKENESS);
        assert!(natural_likeness(&play(first), &expected) < NATURAL_LIKENESS);
    }

    #[test]
    fn missing_repeated_and_silent_frames_are_noticed() {
        let mut missing = pieces();
        missing.remove(5000);
        let mut silent = pieces();
        silent.insert(5000, [0; 2]);
        let mut swapped = pieces();
        for frame in &mut swapped {
            frame.reverse();
        }
        let mut muted = pieces();
        muted.extend(muted_period());
        let mut plain = pieces();
        plain.truncate(plain.len() - 1);
        assert_eq!(find_all(&audible(silent.clone()), audible), Ok(()));
        assert!(find_all(&audible(missing.clone()), audible).is_err());
        for frames in [missing, silent, swapped, muted, plain, vec![]] {
            assert!(find_pieces(&frames).is_err());
        }
    }
}
