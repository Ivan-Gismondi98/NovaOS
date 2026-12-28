//! Copia dei documenti su un disco USB, quando il computer non si avvia più.
//!
//! Il disco da riparare viene soltanto letto. Conviene farlo prima di qualunque correzione.

use nova_ui::core::{ButtonStyle, Node, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::ResolvedTheme;

use crate::repair::{Trouble, explain};
use crate::setup::{Screen, Setup};
use crate::view::{BACK, CONTINUE, MAX_LINES, body, button, buttons};

/// Porta qui dalla situazione del disco e dall'esito del controllo.
pub(crate) const SAVE: WidgetId = WidgetId::new("copia-i-documenti");
const SEARCH: WidgetId = WidgetId::new("cerca-di-nuovo");
const PLACE: WidgetId = WidgetId::new("destinazione");

/// Volume di un disco USB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Vuoto se chi ha preparato il disco non gliene ha dato uno.
    pub name: String,
    pub bytes: u64,
    /// Assente se su questo disco non si può scrivere.
    pub free: Option<u64>,
}

/// Esito della copia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Cartella in cui si trovano i documenti.
    pub folder: String,
    pub files: u64,
    pub bytes: u64,
    /// Ciò che non è uguale all'originale, o che manca.
    pub to_check: u64,
    /// Quanti di questi mancano perché non c'era più posto.
    pub too_large: u64,
}

#[derive(Default)]
pub(crate) struct Save {
    /// Assenti finché si cercano.
    places: Option<Vec<Place>>,
    chosen: Option<usize>,
    copied: u64,
    saved: Option<Saved>,
    message: Option<&'static str>,
}

impl Save {
    pub(crate) fn is_searching(&self) -> bool {
        self.places.is_none()
    }

    pub(crate) fn add(&mut self, bytes: u64) {
        self.copied = self.copied.saturating_add(bytes);
    }
}

impl Setup {
    pub(crate) fn begin_save(&mut self) {
        self.save = Save::default();
        self.computer.find_places();
        self.show(Screen::Places, BACK);
    }

    pub(crate) fn end_search(&mut self, places: Vec<Place>) {
        let mut usable = (0..).zip(&places).filter(|(_, place)| place.free.is_some());
        // Con un solo disco adatto non c'è nulla da scegliere.
        self.save.chosen = match (usable.next(), usable.next()) {
            (Some((index, _)), None) => Some(index),
            _ => None,
        };
        self.save.places = Some(places);
        if self.screen == Screen::Places {
            let focus = match self.save.chosen {
                Some(_) => CONTINUE,
                None => SEARCH,
            };
            self.show(Screen::Places, focus);
        }
    }

    pub(crate) fn end_save(&mut self, result: Result<Saved, Trouble>) {
        match result {
            Ok(saved) => {
                self.save.saved = Some(saved);
                self.show(Screen::Saved, CONTINUE);
            }
            Err(trouble) => {
                self.begin_save();
                self.save.message = Some(explain(trouble));
            }
        }
    }

    pub(crate) fn activate_save(&mut self, id: WidgetId) {
        match (self.screen, id) {
            (Screen::Places, BACK) => self.show(Screen::Health, BACK),
            (Screen::Places, SEARCH) if !self.save.is_searching() => self.begin_save(),
            (Screen::Places, CONTINUE) => {
                let Some((place, drive)) = self.save.chosen.zip(self.drive()) else {
                    return;
                };
                let number = drive.number;
                self.computer.save_documents(number, place);
                self.save.copied = 0;
                self.show(Screen::Saving, CONTINUE);
            }
            (Screen::Places, id) => {
                let places = self.save.places.as_deref().unwrap_or_default();
                let mut indices = (0..).zip(places);
                let found = indices.find(|(index, _)| id == PLACE.item(*index as u32));
                if let Some((index, _)) = found.filter(|(_, place)| place.free.is_some()) {
                    self.save.chosen = Some(index);
                }
            }
            (Screen::Saved, CONTINUE) => self.show(Screen::Health, BACK),
            _ => {}
        }
    }

    pub(crate) fn places(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let title = "Dove copiare i documenti?";
        let mut rows = vec![Node::paragraph(title, TextRole::Title)];
        rows.extend(self.save.message.map(body));
        rows.push(
            body("Collega un disco USB. Il disco da riparare non cambia, e i file già presenti sul disco USB restano.")
                .secondary(),
        );
        rows.push(match self.save.places.as_deref() {
            None => body("Ricerca dei dischi USB in corso."),
            Some([]) => body("Nessun disco USB adatto. Collegane uno, poi cerca di nuovo."),
            Some(places) => {
                let items: Vec<_> = (0..)
                    .zip(places)
                    .map(|(index, place)| {
                        let name = match &*place.name {
                            "" => "Disco USB senza nome",
                            name => name,
                        };
                        let detail = match place.free {
                            Some(free) => {
                                format!("{} liberi su {}", size(free), size(place.bytes))
                            }
                            None => format!("{}, qui non si può scrivere", size(place.bytes)),
                        };
                        Node::list_item(PLACE.item(index), "disks", name, detail)
                            .selected(self.save.chosen == Some(index as usize))
                            .disabled(place.free.is_none())
                    })
                    .collect();
                let is_long = places.len() > MAX_LINES / 2;
                self.list("Dischi USB", items, is_long, theme)
            }
        });
        let search = button(SEARCH, "Cerca di nuovo", ButtonStyle::Secondary);
        let copy = button(CONTINUE, "Copia", ButtonStyle::Primary);
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [
                search.disabled(self.save.is_searching()),
                copy.disabled(self.save.chosen.is_none()),
            ],
        ));
        rows
    }

    pub(crate) fn saving(&self) -> Vec<Node> {
        vec![
            Node::paragraph("Copia dei documenti", TextRole::Title),
            body(format!("Copiati finora: {}.", size(self.save.copied))),
            body("Alla fine ogni file viene riletto. Non spegnere il computer e non togliere i dischi.")
                .secondary(),
        ]
    }

    pub(crate) fn saved(&self) -> Vec<Node> {
        let Some(saved) = &self.save.saved else {
            return Vec::new();
        };
        let count = |number, one: &str, many: &str| match number {
            1 => format!("1 {one}"),
            number => format!("{number} {many}"),
        };
        let title = match (saved.files, saved.to_check) {
            (0, 0) => "Non ci sono documenti da copiare",
            (_, 0) => "I documenti sono al sicuro",
            _ => "Copia finita, con qualcosa da controllare",
        };
        let mut rows = vec![
            Node::paragraph(title, TextRole::Title),
            body(format!(
                "{}, {}, nella cartella «{}». Ora puoi togliere il disco USB.",
                count(saved.files, "file copiato", "file copiati"),
                size(saved.bytes),
                saved.folder
            )),
        ];
        if saved.to_check > 0 {
            let to_check = count(
                saved.to_check,
                "elemento non è uguale all'originale, o manca",
                "elementi non sono uguali agli originali, o mancano",
            );
            rows.push(body(format!(
                "{to_check}: li trovi in «{}», nella stessa cartella.",
                nova_recovery::REPORT
            )));
        }
        if saved.too_large > 0 {
            rows.push(body(
                "Sul disco USB è finito il posto: ripeti la copia su uno più grande.",
            ));
        }
        rows.push(buttons(
            None,
            [button(CONTINUE, "Continua", ButtonStyle::Primary)],
        ));
        rows
    }
}
