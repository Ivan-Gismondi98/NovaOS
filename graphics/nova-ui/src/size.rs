//! Quantità di dati, in parole per l'utente.

/// Per esempio «12,4 MB».
#[must_use]
pub fn size(bytes: u64) -> String {
    let units = ["kB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} byte");
    }
    let mut tenths = bytes / 100;
    let mut unit = 0;
    while tenths >= 10_000 && unit + 1 < units.len() {
        tenths /= 1000;
        unit += 1;
    }
    format!("{},{} {}", tenths / 10, tenths % 10, units[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_readable() {
        assert_eq!(size(999), "999 byte");
        assert_eq!(size(1000), "1,0 kB");
        assert_eq!(size(999_999), "999,9 kB");
        assert_eq!(size(1_250_000), "1,2 MB");
        assert_eq!(size(u64::MAX), "18446744,0 TB");
    }
}
