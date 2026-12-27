//! Data dell'orologio del computer.

/// Data e ora come le fornisce il firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Minuti da aggiungere per ottenere l'ora universale. Se il firmware non lo sa vale zero.
    pub to_universal: i16,
}

/// Secondi dal 1970, senza controllare che la data esista.
#[must_use]
pub fn seconds(date: Date) -> i64 {
    // L'anno comincia a marzo, così il giorno in più di quelli bisestili è l'ultimo.
    let is_early = date.month <= 2;
    let year = i64::from(date.year) - i64::from(is_early);
    let month = i64::from(date.month) + if is_early { 9 } else { -3 };
    let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    /// Dal 1° marzo dell'anno zero al 1° gennaio 1970.
    const TO_1970: i64 = 719_468;
    let days = year * 365 + leap_days + (153 * month + 2) / 5 + i64::from(date.day) - 1 - TO_1970;
    let minutes = i64::from(date.hour) * 60 + i64::from(date.minute) + i64::from(date.to_universal);
    days * 86_400 + minutes * 60 + i64::from(date.second)
}
