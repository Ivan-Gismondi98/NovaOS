//! Contenuti compressi da Windows con il metodo LZNT1.

use nova_vfs::Error;

/// Byte di una parte prima della compressione.
const PART: usize = 4096;

/// Riempie `target`. Ciò che manca alla fine vale zero.
pub(crate) fn expand(mut source: &[u8], target: &mut [u8]) -> Result<(), Error> {
    for part in target.chunks_mut(PART) {
        let written = match source.split_first_chunk() {
            // Uno zero, o la fine dei dati, conclude.
            None | Some((&[0, 0], _)) => 0,
            Some((head, rest)) => {
                let head = u16::from_le_bytes(*head);
                let length = usize::from(head & 0xfff) + 1;
                let (data, rest) = rest.split_at_checked(length).ok_or(Error::Damaged)?;
                source = rest;
                if head & 0x8000 != 0 {
                    expand_part(data, part)?
                } else {
                    let target = part.get_mut(..length).ok_or(Error::Damaged)?;
                    target.copy_from_slice(data);
                    length
                }
            }
        };
        part[written..].fill(0);
    }
    Ok(())
}

/// Restituisce i byte scritti.
fn expand_part(source: &[u8], target: &mut [u8]) -> Result<usize, Error> {
    let mut source = source.iter().copied();
    let mut done = 0;
    while let Some(flags) = source.next() {
        for bit in 0..8 {
            let Some(first) = source.next() else {
                break;
            };
            if flags & (1 << bit) == 0 {
                *target.get_mut(done).ok_or(Error::Damaged)? = first;
                done += 1;
                continue;
            }
            // Una parte già scritta, da ripetere. Più si avanza, più bit servono a dire da dove.
            let second = source.next().ok_or(Error::Damaged)?;
            let value = usize::from(u16::from_le_bytes([first, second]));
            let last = done.checked_sub(1).ok_or(Error::Damaged)?;
            let bits = (usize::BITS - (last >> 4).leading_zeros()).min(8);
            let length = (value & (0xfff >> bits)) + 3;
            let distance = (value >> (12 - bits)) + 1;
            let start = done.checked_sub(distance).ok_or(Error::Damaged)?;
            let end = done + length;
            if end > target.len() {
                return Err(Error::Damaged);
            }
            // Le due parti possono sovrapporsi.
            for index in 0..length {
                target[done + index] = target[start + index];
            }
            done = end;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn repeated_parts_are_expanded() {
        // Esempio della documentazione di Microsoft (MS-XCA).
        let source = [
            0x38, 0xb0, 0x88, 0x46, 0x23, 0x20, 0x00, 0x20, 0x47, 0x20, 0x41, 0x00, 0x10, 0xa2,
            0x47, 0x01, 0xa0, 0x45, 0x20, 0x44, 0x00, 0x08, 0x45, 0x01, 0x50, 0x79, 0x00, 0xc0,
            0x45, 0x20, 0x05, 0x24, 0x13, 0x88, 0x05, 0xb4, 0x02, 0x4a, 0x44, 0xef, 0x03, 0x58,
            0x02, 0x8c, 0x09, 0x16, 0x01, 0x48, 0x45, 0x00, 0xbe, 0x00, 0x9e, 0x00, 0x04, 0x01,
            0x18, 0x90, 0x00,
        ];
        let expected = b"F# F# G A A G F# E D D E F# F# E E F# F# G A A G F# E D D E F# E D D E E \
            F# D E F# G F# D E F# G F# E D E A F# F# G A A G F# E D D E F# E D D\0";
        let mut target = vec![1; 5000];
        expand(&source, &mut target).unwrap();
        assert_eq!(&target[..expected.len()], expected);
        assert!(target[expected.len()..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn plain_and_long_parts() {
        let mut source = vec![0xff, 0x3f];
        source.extend((0..PART).map(|index| (index % 251) as u8));
        // Un solo byte ripetuto fino alla fine della parte.
        source.extend([0x03, 0xb0, 0x02, b'a', 0xfc, 0x0f]);
        let mut target = vec![1; 3 * PART];
        expand(&source, &mut target).unwrap();
        assert!(target[..PART] == source[2..PART + 2]);
        assert_eq!(target[PART..PART + 4097 - 1], vec![b'a'; 4096]);
        assert_eq!(target[2 * PART..], vec![0; PART]);
    }

    #[test]
    fn altered_data_are_refused() {
        let cases: [&[u8]; 5] = [
            &[0x10, 0xb0, 0],
            &[0x02, 0xb0, 0x01, 0, 0],
            &[0x03, 0xb0, 0x02, b'a', 0x01, 0x10],
            &[0x02, 0xb0, 0x02, b'a', 0x01],
            &[0x03, 0xb0, 0x02, b'a', 0xff, 0x0f],
        ];
        for source in cases {
            let mut target: Vec<u8> = vec![0; PART];
            assert_eq!(
                expand(source, &mut target),
                Err(Error::Damaged),
                "{source:x?}"
            );
        }
    }
}
