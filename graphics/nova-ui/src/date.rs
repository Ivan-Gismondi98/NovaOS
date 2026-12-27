//! Giorni del calendario.

/// Anno, mese e giorno, da un istante in secondi dal 1970.
#[must_use]
pub fn calendar(seconds: u64) -> (u64, u16, u16) {
    // Anni che iniziano il primo marzo, così il giorno in più è l'ultimo.
    let days = seconds / 86400 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    (year + era * 400 + next, month as u16, day as u16)
}

/// Giorno in breve, per esempio `sab 26 dic`.
#[must_use]
pub fn short_date(seconds: u64) -> String {
    const DAYS: [&str; 7] = ["gio", "ven", "sab", "dom", "lun", "mar", "mer"];
    const MONTHS: [&str; 12] = [
        "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
    ];
    // Il primo gennaio 1970 era giovedì.
    let weekday = DAYS[(seconds / 86400 % 7) as usize];
    let (_, month, day) = calendar(seconds);
    format!("{weekday} {day} {}", MONTHS[usize::from(month - 1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_dates_are_readable() {
        assert_eq!(short_date(0), "gio 1 gen");
        assert_eq!(short_date(951_782_400), "mar 29 feb");
        assert_eq!(short_date(1_798_243_200), "sab 26 dic");
        assert_eq!(short_date(1_798_761_599), "gio 31 dic");
        assert_eq!(short_date(1_798_761_600), "ven 1 gen");
    }
}
