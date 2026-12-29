//! `date` e `sleep`.

use std::ffi::OsString;
use std::io::Write;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::arguments::{Arguments, usage};
use crate::{Context, Failure, Outcome};

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// Come `date` di GNU con la lingua `C`.
const USUAL: &str = "%a %b %e %H:%M:%S %Z %Y";

/// Una data e un'ora UTC, nel calendario gregoriano.
pub(crate) struct Moment {
    /// Secondi dal 1970.
    seconds: i64,
    nanoseconds: u32,
    year: i64,
    /// Da 1.
    month: u32,
    day: u32,
}

impl Moment {
    pub(crate) fn new(time: SystemTime) -> Self {
        let (seconds, nanoseconds) = match time.duration_since(UNIX_EPOCH) {
            Ok(since) => (since.as_secs() as i64, since.subsec_nanos()),
            Err(before) => {
                let before = before.duration();
                let rest = before.subsec_nanos();
                let seconds = -(before.as_secs() as i64);
                if rest == 0 {
                    (seconds, 0)
                } else {
                    (seconds - 1, 1_000_000_000 - rest)
                }
            }
        };
        // Conta i giorni dal 1° marzo dell'anno 0: il giorno in più è l'ultimo dell'anno. Il ciclo dura 400 anni.
        const CYCLE: i64 = 146_097;
        let days = seconds.div_euclid(86_400) + 719_468;
        let day = days.rem_euclid(CYCLE);
        let year = (day - day / 1460 + day / 36_524 - day / (CYCLE - 1)) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let day = day - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        Self {
            seconds,
            nanoseconds,
            year: year + days.div_euclid(CYCLE) * 400 + i64::from(month <= 2),
            month: month as u32,
            day: day as u32,
        }
    }

    fn clock(&self) -> [i64; 3] {
        let second = self.seconds.rem_euclid(86_400);
        [second / 3600, second / 60 % 60, second % 60]
    }

    /// Domenica è zero.
    fn weekday(&self) -> usize {
        (self.seconds.div_euclid(86_400) + 4).rem_euclid(7) as usize
    }

    /// Da 1.
    fn day_of_year(&self) -> u32 {
        let is_leap = self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0);
        let lengths = [
            31,
            28 + u32::from(is_leap),
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
        ];
        lengths[..self.month as usize - 1].iter().sum::<u32>() + self.day
    }

    /// Per `ls -l`.
    pub(crate) fn short(&self) -> String {
        self.format("%Y-%m-%d %H:%M").unwrap_or_default()
    }

    /// Le lettere di `date`. L'errore è quella sconosciuta.
    fn format(&self, format: &str) -> Result<String, char> {
        let [hour, minute, second] = self.clock();
        let day = DAYS[self.weekday()];
        let month = MONTHS[self.month as usize - 1];
        let half = (hour + 11) % 12 + 1;
        let mut text = String::new();
        let mut letters = format.chars();
        while let Some(letter) = letters.next() {
            if letter != '%' {
                text.push(letter);
                continue;
            }
            let Some(letter) = letters.next() else {
                text.push('%');
                break;
            };
            text += &match letter {
                '%' => "%".into(),
                'n' => "\n".into(),
                't' => "\t".into(),
                'Y' => self.year.to_string(),
                'C' => format!("{:02}", self.year / 100),
                'y' => format!("{:02}", self.year.rem_euclid(100)),
                'm' => format!("{:02}", self.month),
                'd' => format!("{:02}", self.day),
                'e' => format!("{:2}", self.day),
                'j' => format!("{:03}", self.day_of_year()),
                'H' => format!("{hour:02}"),
                'I' => format!("{half:02}"),
                'k' => format!("{hour:2}"),
                'M' => format!("{minute:02}"),
                'S' => format!("{second:02}"),
                'N' => format!("{:09}", self.nanoseconds),
                's' => self.seconds.to_string(),
                'p' => if hour < 12 { "AM" } else { "PM" }.into(),
                'A' => day.into(),
                'a' => day[..3].into(),
                'B' => month.into(),
                'b' | 'h' => month[..3].into(),
                'u' => (self.weekday() + 6)
                    .rem_euclid(7)
                    .wrapping_add(1)
                    .to_string(),
                'w' => self.weekday().to_string(),
                'Z' => "UTC".into(),
                'z' => "+0000".into(),
                'F' => self.format("%Y-%m-%d")?,
                'D' | 'x' => self.format("%m/%d/%y")?,
                'T' | 'X' => self.format("%H:%M:%S")?,
                'R' => self.format("%H:%M")?,
                'c' => self.format("%a %b %e %H:%M:%S %Y")?,
                other => return Err(other),
            };
        }
        Ok(text)
    }
}

/// `date [-u] [+FORMATO]`
pub fn date(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    // Senza un fuso orario l'ora è sempre UTC: `-u` è già vero.
    let arguments = Arguments::parse(arguments, &[('u', "utc", false)])?;
    let format = match &*arguments.names {
        [] => USUAL,
        [format] => {
            let format = format.to_str().and_then(|format| format.strip_prefix('+'));
            format.ok_or_else(|| {
                usage("l'ora si cambia dalle Impostazioni; un formato comincia con +")
            })?
        }
        _ => return Err(usage("un solo formato")),
    };
    let text = Moment::new(SystemTime::now()).format(format);
    let text = text.map_err(|letter| usage(format!("formato sconosciuto: %{letter}")))?;
    writeln!(context.output, "{text}")?;
    Ok(())
}

/// `sleep DURATA...`, in secondi o seguita da `s`, `m`, `h` o `d`.
pub fn sleep(_: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let arguments = Arguments::parse(arguments, &[])?;
    if arguments.names.is_empty() {
        return Err(usage("manca la durata"));
    }
    let mut total = Duration::ZERO;
    for name in &arguments.names {
        total = total.saturating_add(duration(&name.to_string_lossy())?);
    }
    thread::sleep(total);
    Ok(())
}

fn duration(text: &str) -> Result<Duration, Failure> {
    let (number, unit) = match text.char_indices().last() {
        Some((index, unit @ ('s' | 'm' | 'h' | 'd'))) => (&text[..index], unit),
        _ => (text, 's'),
    };
    let unit = match unit {
        's' => 1.0,
        'm' => 60.0,
        'h' => 3600.0,
        _ => 86_400.0,
    };
    let is_number = number
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    let seconds = number.parse::<f64>().ok().filter(|_| is_number);
    let duration = seconds.and_then(|seconds| Duration::try_from_secs_f64(seconds * unit).ok());
    duration.ok_or_else(|| usage(format!("durata non valida: {text}")))
}
