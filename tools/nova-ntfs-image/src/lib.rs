//! Volume NTFS di prova, creato su Linux da `examples/crea.rs` con gli strumenti `ntfs-3g`.
//!
//! Crearlo richiede di montarlo, da amministratore: per questo si conserva già pronto, in forma compatta.

/// Byte del volume.
pub const LENGTH: usize = 30_720 * 512;
/// Righe in cui si divide il volume. Quelle vuote non si conservano.
const LINE: usize = 16;
/// Al posto dei byte c'è la loro posizione in [`known`].
const IS_KNOWN: u32 = 1 << 31;
/// Byte che si comprimono insieme.
const UNIT: usize = 65536;

pub const TEXT: &str = "scritto da un altro sistema\n";
/// Nomi dello stesso file nella cartella `Molti nomi`.
pub const NAMES: u32 = 150;

/// Contenuto dei file grandi.
#[must_use]
pub fn large() -> Vec<u8> {
    (0..1_000_003_u32)
        .map(|index| (index / 7 % 251) as u8)
        .collect()
}

/// Contenuto del file compresso: testo, zeri e byte che non si ripetono.
#[must_use]
pub fn compressed() -> Vec<u8> {
    let mut data = Vec::new();
    for line in 0..2000 {
        data.extend(format!("Riga {line} di un testo che si ripete\n").bytes());
    }
    data.resize(3 * UNIT, 0);
    data.extend(noise());
    data.extend(TEXT.bytes());
    data
}

/// Contenuti da non conservare, perché si possono ricreare.
fn known() -> Vec<u8> {
    let mut data = large();
    data.resize(data.len().next_multiple_of(4096), 0);
    data.extend(noise());
    data
}

/// Contenuto del file diviso in molte parti: quattro byte ogni otto KiB, il resto non è sul disco.
#[must_use]
pub fn divided() -> Vec<u8> {
    let mut data = vec![0; 500 * 8192 + 100];
    for (index, part) in data.chunks_mut(8192).enumerate() {
        part[..4].copy_from_slice(&(index as u32 + 1).to_le_bytes());
    }
    data
}

fn noise() -> impl Iterator<Item = u8> {
    let mut state = 1_u32;
    std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    })
    .take(UNIT)
}

/// Riduce un volume alle sole righe non vuote.
///
/// # Panics
///
/// Se il volume non ha la lunghezza prevista.
#[must_use]
pub fn pack(volume: &[u8]) -> Vec<u8> {
    assert_eq!(volume.len(), LENGTH);
    let known = known();
    let (lines, _) = volume.as_chunks::<LINE>();
    let is_empty = |index: usize| lines[index] == [0; LINE];
    let mut packed = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if is_empty(index) {
            index += 1;
            continue;
        }
        let start = index;
        let block = volume.get(start * LINE..start * LINE + 4096);
        let place = block.and_then(|block| {
            let mut blocks = known.as_chunks::<4096>().0.iter();
            blocks.position(|candidate| candidate[..] == *block)
        });
        if let Some(place) = place {
            index += 4096 / LINE;
            let words = [
                start as u32,
                (4096 / LINE as u32) | IS_KNOWN,
                place as u32 * 4096,
            ];
            packed.extend(words.into_iter().flat_map(u32::to_le_bytes));
            continue;
        }
        while index < lines.len() && index - start < 4096 / LINE && !is_empty(index) {
            index += 1;
        }
        let words = [start as u32, (index - start) as u32];
        packed.extend(words.into_iter().flat_map(u32::to_le_bytes));
        packed.extend(lines[start..index].as_flattened());
    }
    packed
}

/// Restituisce il volume, o nulla se quello conservato è alterato.
#[must_use]
pub fn build() -> Option<Vec<u8>> {
    unpack(include_bytes!("volume.bin"), &known())
}

/// Come [`build`], ma con zeri al posto del contenuto dei file grandi: le strutture sono le stesse.
#[must_use]
pub fn build_empty() -> Option<Vec<u8>> {
    unpack(include_bytes!("volume.bin"), &vec![0; known().len()])
}

fn unpack(mut packed: &[u8], known: &[u8]) -> Option<Vec<u8>> {
    let mut volume = vec![0; LENGTH];
    let word = |packed: &mut &[u8]| {
        let (bytes, rest) = packed.split_first_chunk()?;
        *packed = rest;
        Some(u32::from_le_bytes(*bytes))
    };
    while !packed.is_empty() {
        let start = word(&mut packed)? as usize * LINE;
        let count = word(&mut packed)?;
        let length = (count & !IS_KNOWN) as usize * LINE;
        let source = if count & IS_KNOWN == 0 {
            let (source, rest) = packed.split_at_checked(length)?;
            packed = rest;
            source
        } else {
            let place = word(&mut packed)? as usize;
            known.get(place..place + length)?
        };
        volume
            .get_mut(start..start + length)?
            .copy_from_slice(source);
    }
    Some(volume)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_is_the_same_after_packing() {
        let mut volume = vec![0; LENGTH];
        volume[100..5000].fill(7);
        volume[8192..8192 + 8192].copy_from_slice(&large()[4096..12288]);
        volume[LENGTH - 1] = 1;
        assert!(unpack(&pack(&volume), &known()) == Some(volume));
    }
}
