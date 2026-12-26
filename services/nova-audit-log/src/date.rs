//! Data in forma leggibile, senza fusi orari.

use core::fmt;
use core::time::Duration;

/// Istante, contato dal 1970, nella forma `2026-12-26T01:02:03Z`. Un trattino se è sconosciuto.
pub(crate) struct Date(pub(crate) Option<Duration>);

impl fmt::Display for Date {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        const DAY: u64 = 24 * 60 * 60;
        let Some(time) = self.0 else {
            return formatter.write_str("-");
        };
        let (days, seconds) = (time.as_secs() / DAY, time.as_secs() % DAY);
        // Gli anni iniziano da marzo, così il giorno bisestile è l'ultimo. Il ciclo del calendario
        // dura 400 anni, cioè 146097 giorni; il primo marzo dell'anno 0 precede il 1970 di 719468.
        let days = days + 719_468;
        let (cycle, day) = (days / 146_097, days % 146_097);
        let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let day = day - (153 * month + 2) / 5 + 1;
        let (month, next) = if month < 10 {
            (month + 3, 0)
        } else {
            (month - 9, 1)
        };
        write!(
            formatter,
            "{:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            cycle * 400 + year + next,
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn dates_match_the_calendar() {
        // Valori di `date -u -d @secondi`.
        for (seconds, expected) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_798_675_199, "2026-12-30T23:59:59Z"),
            (1_798_761_600, "2027-01-01T00:00:00Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            let date = Date(Some(Duration::from_secs(seconds)));
            assert_eq!(date.to_string(), expected);
        }
        assert_eq!(Date(None).to_string(), "-");
    }
}
