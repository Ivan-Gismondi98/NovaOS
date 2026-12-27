//! Pagina "Data e ora", seconda parte: il luogo di cui si segue l'ora.

use nova_preferences::{Preferences, TimeZone};
use nova_ui::core::{Action, Length, Node, TextRole, WidgetId};
use nova_ui::fold;
use nova_ui::theme::{ResolvedTheme, base};

use crate::account::field;
use crate::pages::{caption, fact, group, heading, reset};
use crate::{Page, Settings};

pub const PLACE: WidgetId = WidgetId::new("luogo");
const ZONE: WidgetId = WidgetId::new("fuso-orario");
/// Larghezza che basta a un luogo e al suo Paese con il testo al 100%.
const WIDTH: f32 = 230.0;

/// Identifica un luogo, dalla posizione in [`TimeZone::all`].
#[must_use]
pub fn zone_id(index: u32) -> WidgetId {
    ZONE.item(index)
}

impl Settings {
    pub(crate) fn show_zone(
        &self,
        preferences: &Preferences,
        theme: &ResolvedTheme,
        width: f32,
    ) -> Vec<Node> {
        let scale = theme.text_scale.factor();
        let place = fold(self.place.text());
        let found: Vec<Node> = (0..)
            .zip(TimeZone::all())
            .map(|(index, zone)| (index, zone, format!("{}, {}", zone.city(), zone.country())))
            .filter(|(.., name)| fold(name).contains(place.trim()))
            .map(|(index, zone, name)| {
                Node::radio(zone_id(index), name, zone == preferences.time_zone)
            })
            .collect();
        let columns = ((width / (WIDTH * scale)) as usize).max(1);
        let list = if found.is_empty() {
            let text =
                "Nessun luogo trovato. Prova con il Paese, o con una città che ha la stessa ora.";
            Node::paragraph(text, TextRole::Body)
        } else {
            let rows = found.chunks(columns).map(|row| {
                let missing = (row.len()..columns).map(|_| Node::spacer());
                let row: Vec<Node> = row.iter().cloned().chain(missing).collect();
                Node::row(row).gap(base::SPACE_2)
            });
            Node::column(rows.collect::<Vec<_>>())
        };
        let zone = preferences.time_zone;
        let mut nodes = self.show_clock(theme);
        nodes.extend([
            group([
                heading("Fuso orario"),
                fact("In uso", &format!("{}, {}", zone.city(), zone.country())),
                caption(
                    "L'orologio, l'aspetto automatico e le date dei file seguono l'ora di questo luogo. L'ora legale \
                     cambia da sola.",
                ),
            ]),
            field(
                PLACE,
                "Cerca una città o un Paese",
                &self.place,
                None,
                scale,
            ),
            list.width(Length::Fill),
            reset(),
        ]);
        nodes
    }

    /// Falso se l'azione non riguarda il fuso orario.
    pub(crate) fn act_on_zone(&mut self, action: &Action) -> bool {
        if self.page != Page::Time {
            return false;
        }
        match action {
            Action::Edit(PLACE, command) => {
                self.place.apply(*command);
                true
            }
            Action::Activate(id) => {
                let mut zones = (0..).zip(TimeZone::all());
                let Some((_, zone)) = zones.find(|(index, _)| *id == zone_id(*index)) else {
                    return false;
                };
                self.change(&format!("fuso-orario = {}", zone.name()));
                true
            }
            _ => false,
        }
    }
}
