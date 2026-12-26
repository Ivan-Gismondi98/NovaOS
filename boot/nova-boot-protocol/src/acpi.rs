//! Controllo della RSDP, il punto di partenza delle tabelle ACPI.

const SIGNATURE: &[u8] = b"RSD PTR ";
/// Lunghezza della struttura in ACPI 1.0 e, dalla revisione 2, quella con i campi estesi.
pub(crate) const SHORT: usize = 20;
pub(crate) const EXTENDED: usize = 36;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RsdpError {
    Length,
    Signature,
    Checksum,
    /// Indirizzo della tabella successiva assente.
    Table,
}

/// Dati verificati della RSDP. L'indirizzo che contiene resta da controllare prima dell'uso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rsdp {
    pub revision: u8,
    /// Indirizzo fisico della tabella XSDT, oppure della RSDT con ACPI 1.0.
    pub table: u64,
}

impl Rsdp {
    pub fn parse(bytes: &[u8]) -> Result<Self, RsdpError> {
        let short = bytes.first_chunk::<SHORT>().ok_or(RsdpError::Length)?;
        if !short.starts_with(SIGNATURE) {
            return Err(RsdpError::Signature);
        }
        check_sum(short)?;

        let revision = short[15];
        let table = if revision < 2 {
            let [.., a, b, c, d] = *short;
            u64::from(u32::from_le_bytes([a, b, c, d]))
        } else {
            let extended = bytes.first_chunk::<EXTENDED>().ok_or(RsdpError::Length)?;
            check_sum(extended)?;
            let [a, b, c, d, e, f, g, h] =
                *extended[24..].first_chunk::<8>().ok_or(RsdpError::Length)?;
            u64::from_le_bytes([a, b, c, d, e, f, g, h])
        };
        if table == 0 {
            return Err(RsdpError::Table);
        }
        Ok(Self { revision, table })
    }
}

/// La somma di tutti i byte deve avere gli otto bit bassi a zero.
fn check_sum(bytes: &[u8]) -> Result<(), RsdpError> {
    match bytes.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte)) {
        0 => Ok(()),
        _ => Err(RsdpError::Checksum),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix_sum(bytes: &mut [u8], position: usize) {
        bytes[position] = 0;
        let sum = bytes.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
        bytes[position] = sum.wrapping_neg();
    }

    fn table(revision: u8) -> [u8; EXTENDED] {
        let mut bytes = [0; EXTENDED];
        bytes[..8].copy_from_slice(SIGNATURE);
        bytes[15] = revision;
        bytes[16..20].copy_from_slice(&0x1000_u32.to_le_bytes());
        bytes[20..24].copy_from_slice(&36_u32.to_le_bytes());
        bytes[24..32].copy_from_slice(&0x1_0000_2000_u64.to_le_bytes());
        fix_sum(&mut bytes[..SHORT], 8);
        fix_sum(&mut bytes, 32);
        bytes
    }

    #[test]
    fn reads_both_formats() {
        let old = Rsdp::parse(&table(0)[..SHORT]).unwrap();
        assert_eq!((old.revision, old.table), (0, 0x1000));
        let new = Rsdp::parse(&table(2)).unwrap();
        assert_eq!((new.revision, new.table), (2, 0x1_0000_2000));
    }

    #[test]
    fn rejects_altered_tables() {
        assert_eq!(Rsdp::parse(&table(0)[..19]), Err(RsdpError::Length));
        assert_eq!(Rsdp::parse(&table(2)[..35]), Err(RsdpError::Length));

        let mut bytes = table(2);
        bytes[0] = b'X';
        assert_eq!(Rsdp::parse(&bytes), Err(RsdpError::Signature));
        for position in [10, 25] {
            let mut bytes = table(2);
            bytes[position] ^= 1;
            assert_eq!(Rsdp::parse(&bytes), Err(RsdpError::Checksum), "{position}");
        }

        let mut bytes = table(2);
        bytes[24..32].fill(0);
        fix_sum(&mut bytes, 32);
        assert_eq!(Rsdp::parse(&bytes), Err(RsdpError::Table));
    }
}
