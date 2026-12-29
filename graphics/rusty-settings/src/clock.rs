//! Pagina "Data e ora", prima parte: regolare la data, che vale per tutto il computer.

use nova_preferences::TimeZone;
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{calendar, first_second};

use crate::account::{Refusal, done, field};
use crate::pages::{caption, fact, group, heading};
use crate::{Page, Settings};

pub const DAY: WidgetId = WidgetId::new("giorno");
pub const TIME: WidgetId = WidgetId::new("ora");
pub const SET: WidgetId = WidgetId::new("regola-data");
const RESTORE: WidgetId = WidgetId::new("orologio-del-computer");
/// Più di quanto serva a una data scritta in ogni modo ammesso.
const MAX_TEXT: usize = 16;

#[derive(Debug, Default)]
pub(crate) struct Clock {
    /// Assente se il servizio non risponde, o finché la pagina non è stata aperta.
    is_corrected: Option<bool>,
    day: TextEdit,
    time: TextEdit,
    /// La data è appena stata regolata.
    is_done: bool,
}

/// I numeri di un testo, divisi da qualsiasi altra cosa. `None` se non sono quanti ne servono.
fn numbers<const N: usize>(text: &str) -> Option<[u64; N]> {
    let numbers = text.split(|letter: char| !letter.is_ascii_digit());
    let numbers = numbers.filter(|number| !number.is_empty());
    let numbers: Result<Vec<u64>, _> = numbers.map(str::parse).collect();
    numbers.ok()?.try_into().ok()
}

/// Primo secondo di un giorno scritto come `28/12/2026`.
fn read_day(text: &str) -> Option<u64> {
    let [day, month, year] = numbers(text)?;
    first_second(year, month, day)
}

/// Secondi dalla mezzanotte di un'ora scritta come `14:05` o `1405`.
fn read_time(text: &str) -> Option<u64> {
    let [hour, minute] = numbers(text).or_else(|| {
        let [together] = numbers(text)?;
        (text.trim().len() == 4).then_some([together / 100, together % 100])
    })?;
    (hour < 24 && minute < 60).then_some((hour * 60 + minute) * 60)
}

impl Settings {
    pub(crate) fn open_clock(&mut self) {
        self.clock = Clock {
            is_corrected: self.services.is_date_corrected(),
            ..Clock::default()
        };
        self.open_network_time();
        // Serve a sapere se è un amministratore, e toglie le password scritte altrove.
        self.open_account();
    }

    pub(crate) fn show_clock(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let clock = &self.clock;
        let Some(is_corrected) = clock.is_corrected else {
            return vec![group([
                heading("Per tutto il computer"),
                caption(
                    "Il servizio dell'orologio non risponde. Esci e accedi di nuovo per ricollegarlo.",
                ),
            ])];
        };
        let source = if is_corrected {
            "Regolata"
        } else {
            "Quella dell'orologio del computer"
        };
        let mut nodes = vec![group([
            heading("Per tutto il computer"),
            fact("Data in uso", source),
            caption(
                "Vale per ogni utente. L'orologio del computer non cambia: un altro sistema installato continua a \
                 leggerlo com'è.",
            ),
        ])];
        let scale = theme.text_scale.factor();
        if let Some(unlock) = self.show_unlock(theme, "regolare data e ora") {
            nodes.push(unlock);
            nodes.extend(self.show_network_time(false, scale));
            return nodes;
        }
        let error = |id| self.account.error(id);
        let mut form = vec![
            field(
                DAY,
                "Giorno, come 28/12/2026",
                &clock.day,
                error(DAY),
                scale,
            ),
            field(TIME, "Ora, come 14:05", &clock.time, error(TIME), scale),
            Node::row([
                Node::button(SET, "Regola", ButtonStyle::Secondary),
                Node::button(
                    RESTORE,
                    "Usa l'orologio del computer",
                    ButtonStyle::Secondary,
                )
                .disabled(!is_corrected),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        ];
        form.push(if clock.is_done {
            done("Data e ora sono regolate.")
        } else {
            caption(
                "L'ora è quella del luogo scelto qui sotto. Senza il giorno resta quello di oggi.",
            )
        });
        nodes.push(group(form));
        nodes.extend(self.show_network_time(true, scale));
        nodes
    }

    /// Falso se l'azione non riguarda la data.
    pub(crate) fn act_on_clock(&mut self, action: &Action) -> bool {
        if self.page != Page::Time {
            return false;
        }
        match *action {
            Action::Edit(id @ (DAY | TIME), command) => {
                let clock = &mut self.clock;
                let edit = if id == DAY {
                    &mut clock.day
                } else {
                    &mut clock.time
                };
                let is_full = edit.text().len() >= MAX_TEXT;
                if !(matches!(command, EditCommand::Insert(_)) && is_full) {
                    edit.apply(command);
                }
                clock.is_done = false;
                self.account.edited();
            }
            Action::Submit(DAY | TIME) | Action::Activate(SET) => {
                if let Some(date) = self.wanted_date() {
                    self.set_date(Some(date));
                }
            }
            Action::Activate(RESTORE) => self.set_date(None),
            _ => return false,
        }
        true
    }

    /// Data scritta dall'utente, in secondi dal 1970. Se non è valida indica perché.
    fn wanted_date(&mut self) -> Option<u64> {
        let preferences = self.preferences.as_ref();
        let zone = preferences.map_or(TimeZone::INITIAL, |preferences| preferences.time_zone);
        let day = if self.clock.day.text().trim().is_empty() {
            let now = nova_time_zone::local_seconds(zone, self.services.date());
            let (year, month, day) = calendar(now);
            first_second(year, month.into(), day.into())
        } else {
            read_day(self.clock.day.text())
        };
        let Some(day) = day else {
            self.account
                .refuse(DAY, "Scrivi giorno, mese e anno, come 28/12/2026");
            return None;
        };
        let Some(time) = read_time(self.clock.time.text()) else {
            self.account.refuse(TIME, "Scrivi ore e minuti, come 14:05");
            return None;
        };
        Some(nova_time_zone::utc_seconds(zone, day + time))
    }

    fn set_date(&mut self, date: Option<u64>) {
        self.problem = None;
        self.clock.is_done = false;
        match self.services.set_date(date) {
            Ok(()) => {
                self.clock = Clock {
                    is_done: true,
                    ..Clock::default()
                };
                self.account.edited();
            }
            Err(Refusal::Expired) => self.lock_again(),
            Err(Refusal::Date) => self.account.refuse(DAY, "Scegli un anno dal 2020 al 2099"),
            Err(_) => self.problem = Some("La data non è cambiata. Riprova.".into()),
        }
        // Lo stato vero è quello del servizio.
        self.read_correction();
    }

    /// Vero se è cambiato chi decide la data.
    pub(crate) fn read_correction(&mut self) -> bool {
        let is_corrected = self.services.is_date_corrected();
        let is_new = is_corrected != self.clock.is_corrected;
        self.clock.is_corrected = is_corrected;
        is_new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_times_are_written_in_several_ways() {
        for text in ["28/12/2026", " 28.12.2026", "28 12 2026", "28-12-2026"] {
            assert_eq!(read_day(text), Some(1_798_416_000), "{text}");
        }
        for text in [
            "",
            "28/12",
            "30/2/2027",
            "29/2/2027",
            "0/1/2027",
            "1/13/2027",
            "28/12/26",
        ] {
            assert_eq!(read_day(text), None, "{text}");
        }
        assert!(read_day("29/2/2028").is_some());
        for text in ["14:05", "14.05", "14 5", "1405"] {
            assert_eq!(read_time(text), Some(14 * 3600 + 5 * 60), "{text}");
        }
        for text in ["", "14", "24:00", "14:60", "145", "14:05:06"] {
            assert_eq!(read_time(text), None, "{text}");
        }
    }
}
