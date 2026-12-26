//! Suono dello scenario `audio`: quello da registrare e il controllo di quello riprodotto.

use std::fs;
use std::path::{Path, PathBuf};

use crate::Error;

// Gli stessi valori sono in userland/nova-test-program, `sound.rs`: vanno cambiati insieme.
const PERIOD: u32 = 240;
/// Periodi di ogni brano riprodotto per intero.
const PIECES: [u32; 3] = [200, 7, 60];

type Frame = [i16; 2];

fn frame(piece: u32, index: u32) -> Frame {
    let value = (index * 73 + piece * 9001) as i16 | 1;
    [value, value.wrapping_neg()]
}

/// Campioni da registrare: più di quanti la prova ne possa consumare.
const RECORDED: u32 = 48_000 * 60;
/// Byte prima dei campioni nel file scritto da QEMU.
const HEADER: usize = 44;

pub(crate) fn played(directory: &Path) -> PathBuf {
    directory.join("riprodotto.wav")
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

/// Ogni brano deve essere uscito per intero, nell'ordine e senza interruzioni.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let data = fs::read(played(directory))?;
    let samples = data.get(HEADER..).ok_or("nessun suono riprodotto")?;
    let frames: Vec<Frame> = samples
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
        .collect();
    find_pieces(&frames).map_err(Into::into)
}

fn find_pieces(mut frames: &[Frame]) -> Result<(), String> {
    for (piece, periods) in (0..).zip(PIECES) {
        let expected: Vec<_> = (0..periods * PERIOD)
            .map(|index| frame(piece, index))
            .collect();
        let start = frames
            .windows(expected.len())
            .position(|window| window == expected)
            .ok_or_else(|| {
                // Quanto è uscito prima della differenza aiuta a capire il motivo.
                let longest = (0..frames.len())
                    .map(|start| {
                        let pairs = frames[start..].iter().zip(&expected);
                        pairs.take_while(|(found, wanted)| found == wanted).count()
                    })
                    .max();
                format!(
                    "il brano {piece} non è stato riprodotto per intero: {} campioni su {}",
                    longest.unwrap_or(0),
                    expected.len()
                )
            })?;
        frames = &frames[start + expected.len()..];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces() -> Vec<Frame> {
        let mut frames = vec![[0; 2]; 100];
        for (piece, periods) in (0..).zip(PIECES) {
            frames.extend((0..periods * PERIOD).map(|index| frame(piece, index)));
            frames.extend([[0; 2]; 50]);
        }
        frames
    }

    #[test]
    fn whole_pieces_are_found() {
        assert_eq!(find_pieces(&pieces()), Ok(()));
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
        for frames in [missing, silent, swapped, vec![]] {
            assert!(find_pieces(&frames).is_err());
        }
    }
}
