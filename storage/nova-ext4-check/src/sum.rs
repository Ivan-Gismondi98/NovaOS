//! Somma di controllo delle strutture di ext4: CRC-32C, senza l'inversione finale.

const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = value >> 1 ^ if value & 1 != 0 { 0x82f6_3b78 } else { 0 };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

/// Continua la somma `seed` con altri dati.
pub(crate) fn sum(seed: u32, data: &[u8]) -> u32 {
    data.iter().fold(seed, |value, byte| {
        value >> 8 ^ TABLE[usize::from(value as u8 ^ byte)]
    })
}

#[cfg(test)]
#[test]
fn known_value() {
    assert_eq!(!sum(!0, b"123456789"), 0xe306_9283);
}
