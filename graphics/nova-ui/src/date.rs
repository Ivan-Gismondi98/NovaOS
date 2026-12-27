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

/// Primo secondo di un giorno, dal 1970. `None` se il giorno non esiste, o l'anno non ha quattro cifre.
#[must_use]
pub fn first_second(year: u64, month: u64, day: u64) -> Option<u64> {
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Come in `calendar`, gli anni iniziano il primo marzo.
    let (shifted, month_index) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = shifted * 365 + shifted / 4 - shifted / 100 + shifted / 400;
    let days = days + (153 * month_index + 2) / 5 + day - 1 - 719_468;
    let seconds = days * 86400;
    let (known_year, known_month, known_day) = calendar(seconds);
    // Il 30 febbraio diventerebbe marzo.
    let known = (known_year, u64::from(known_month), u64::from(known_day));
    (known == (year, month, day)).then_some(seconds)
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
    fn days_survive_the_round_trip() {
        for days in 0..60_000 {
            let (year, month, day) = calendar(days * 86400);
            let first = first_second(year, month.into(), day.into());
            assert_eq!(first, Some(days * 86400));
        }
        for (year, month, day) in [
            (2027, 2, 29),
            (2027, 4, 31),
            (2027, 0, 1),
            (2027, 1, 0),
            (1969, 12, 31),
        ] {
            assert_eq!(first_second(year, month, day), None);
        }
    }

    #[test]
    fn short_dates_are_readable() {
        assert_eq!(short_date(0), "gio 1 gen");
        assert_eq!(short_date(951_782_400), "mar 29 feb");
        assert_eq!(short_date(1_798_243_200), "sab 26 dic");
        assert_eq!(short_date(1_798_761_599), "gio 31 dic");
        assert_eq!(short_date(1_798_761_600), "ven 1 gen");
    }
}
