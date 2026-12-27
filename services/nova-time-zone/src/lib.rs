//! Differenza tra l'ora di un luogo e UTC, secondo il database dei fusi orari contenuto nel programma.

#![no_std]
#![forbid(unsafe_code)]

use jiff::Timestamp;
use jiff::tz::TimeZone as Rules;
use nova_preferences::TimeZone;

/// Durata di ogni unità restituita da [`utc_quarters`], in secondi.
pub const QUARTER: i32 = 15 * 60;

/// Quarti d'ora da aggiungere a UTC in questo istante. Zero se il fuso orario o l'istante non sono nel database.
#[must_use]
pub fn utc_quarters(zone: TimeZone, seconds: u64) -> i8 {
    let time = i64::try_from(seconds)
        .ok()
        .and_then(|seconds| Timestamp::from_second(seconds).ok());
    let (Some(time), Ok(rules)) = (time, Rules::get(zone.name())) else {
        return 0;
    };
    i8::try_from(rules.to_offset(time).seconds() / QUARTER).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 27 dicembre 2026 e 1 luglio 2026, a mezzanotte.
    const WINTER: u64 = 1_798_329_600;
    const SUMMER: u64 = 1_782_864_000;

    fn zone(name: &str) -> TimeZone {
        TimeZone::find(name).unwrap()
    }

    #[test]
    fn every_zone_is_known_and_moves_by_quarters() {
        for zone in TimeZone::all() {
            let rules = Rules::get(zone.name()).unwrap();
            for time in [WINTER, SUMMER] {
                let time = Timestamp::from_second(time as i64).unwrap();
                assert_eq!(
                    rules.to_offset(time).seconds() % QUARTER,
                    0,
                    "{}",
                    zone.city()
                );
            }
        }
    }

    #[test]
    fn summer_time_is_applied_on_the_right_second() {
        let rome = zone("Europe/Rome");
        assert_eq!(
            [WINTER, SUMMER].map(|time| utc_quarters(rome, time)),
            [4, 8]
        );
        // 29 marzo 2026, 01:00 UTC.
        let change = 1_774_746_000;
        assert_eq!(utc_quarters(rome, change - 1), 4);
        assert_eq!(utc_quarters(rome, change), 8);
        // A sud l'estate è a dicembre. Alcuni luoghi hanno mezz'ore o quarti d'ora.
        for (name, winter, summer) in [
            ("Australia/Sydney", 44, 40),
            ("America/New_York", -20, -16),
            ("Asia/Kolkata", 22, 22),
            ("Asia/Kathmandu", 23, 23),
            ("Etc/UTC", 0, 0),
        ] {
            let zone = zone(name);
            assert_eq!(utc_quarters(zone, WINTER), winter, "{name}");
            assert_eq!(utc_quarters(zone, SUMMER), summer, "{name}");
        }
        assert_eq!(utc_quarters(rome, u64::MAX), 0);
    }
}
