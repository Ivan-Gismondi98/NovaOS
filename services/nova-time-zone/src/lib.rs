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

/// L'ora di un luogo come se fosse UTC, dai secondi dal 1970.
#[must_use]
pub fn local_seconds(zone: TimeZone, seconds: u64) -> u64 {
    let shift = i64::from(utc_quarters(zone, seconds)) * i64::from(QUARTER);
    seconds.saturating_add_signed(shift)
}

/// L'istante in cui un luogo segna quest'ora: l'inverso di [`local_seconds`]. Un'ora che si ripete, quando finisce l'ora
/// legale, è la prima delle due; una saltata, quando inizia, diventa quella successiva.
#[must_use]
pub fn utc_seconds(zone: TimeZone, local: u64) -> u64 {
    const DAY: u64 = 24 * 60 * 60;
    let shift = |seconds| i64::from(utc_quarters(zone, seconds)) * i64::from(QUARTER);
    // Le differenze del giorno prima e di quello dopo: sono diverse solo vicino a un cambio.
    let [before, after] = [local.saturating_sub(DAY), local.saturating_add(DAY)]
        .map(|near| local.saturating_add_signed(-shift(near)));
    if local_seconds(zone, before) != local && local_seconds(zone, after) == local {
        after
    } else {
        before
    }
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
    fn local_time_is_turned_into_utc() {
        for zone in TimeZone::all() {
            for time in [WINTER, SUMMER] {
                assert_eq!(utc_seconds(zone, local_seconds(zone, time)), time);
            }
        }
        let rome = zone("Europe/Rome");
        // 29 marzo 2026: le 02:30 non esistono, e diventano le 03:30.
        let missing = 1_774_746_000 + 90 * 60;
        assert_eq!(
            local_seconds(rome, utc_seconds(rome, missing)),
            missing + 3600
        );
        // Prima e dopo il cambio l'ora è quella scritta.
        for minutes in [59, 120, 121] {
            let local = 1_774_746_000 + minutes * 60;
            assert_eq!(
                local_seconds(rome, utc_seconds(rome, local)),
                local,
                "{minutes}"
            );
        }
        // 25 ottobre 2026: le 02:30 sono due, e vale la prima, con l'ora legale.
        let repeated = 1_792_893_600 + 30 * 60;
        assert_eq!(utc_seconds(rome, repeated), repeated - 2 * 3600);
        assert_eq!(utc_seconds(rome, repeated + 3600), repeated);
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
