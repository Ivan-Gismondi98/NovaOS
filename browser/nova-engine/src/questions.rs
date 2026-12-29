//! Avvisi, domande e menu di una pagina. Li mostra il browser, con i propri componenti: qui si attende la risposta.

use std::collections::BTreeMap;

use nova_engine_protocol::{
    Answer, Area, Choice, MAX_CHOICE, MAX_CHOICES, MAX_TEXT, Point, Question,
};
use servo::{
    EmbedderControl, EmbedderControlId, PermissionRequest, SelectElement, SelectElementOption,
    SelectElementOptionOrOptgroup, SimpleDialog,
};

use crate::page::shorten;

/// Domande aperte insieme. Oltre, la pagina riceve la risposta di chi chiude senza scegliere.
const MAX_OPEN: usize = 8;

enum Open {
    Dialog(SimpleDialog),
    /// Con l'identificativo di ogni voce, assente se non si può scegliere.
    Choice(SelectElement, Vec<Option<usize>>),
    Permission(PermissionRequest),
}

#[derive(Default)]
pub(crate) struct Questions {
    last: u32,
    /// Un permesso non ha identificativo.
    open: BTreeMap<u32, (Option<EmbedderControlId>, Open)>,
}

fn text(text: &str) -> String {
    shorten(text.into(), MAX_TEXT)
}

fn area(element: &SelectElement) -> Area {
    let place = element.position();
    let near = |place: i32| place.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
    let side = |length: i32| length.clamp(0, u16::MAX.into()) as u16;
    Area {
        start: Point {
            x: near(place.min.x),
            y: near(place.min.y),
        },
        width: side(place.width()),
        height: side(place.height()),
    }
}

/// Le voci, una dopo l'altra, e i loro identificativi.
fn choices(element: &SelectElement) -> (Vec<Choice>, Vec<Option<usize>>) {
    let selected = element.selected_options();
    let one = |option: &SelectElementOption| {
        let choice = Choice {
            label: shorten(option.label.trim().into(), MAX_CHOICE),
            is_title: false,
            is_disabled: option.is_disabled,
            is_selected: selected.contains(&option.id),
        };
        (choice, (!option.is_disabled).then_some(option.id))
    };
    let mut all = Vec::new();
    for option in element.options() {
        match option {
            SelectElementOptionOrOptgroup::Option(option) => all.push(one(option)),
            SelectElementOptionOrOptgroup::Optgroup { label, options } => {
                let title = Choice {
                    label: shorten(label.trim().into(), MAX_CHOICE),
                    is_title: true,
                    ..Choice::default()
                };
                all.push((title, None));
                all.extend(options.iter().map(one));
            }
        }
    }
    all.truncate(MAX_CHOICES);
    all.into_iter().unzip()
}

impl Questions {
    /// Restituisce la domanda da mandare al browser. Ciò che non si sa mostrare si chiude senza scegliere.
    pub(crate) fn add(&mut self, control: EmbedderControl) -> Option<(u32, Question)> {
        if self.open.len() >= MAX_OPEN {
            return None;
        }
        let id = control.id();
        let (question, open) = match control {
            EmbedderControl::SimpleDialog(dialog) => {
                let message = text(dialog.message());
                let question = match &dialog {
                    SimpleDialog::Alert(_) => Question::Alert(message),
                    SimpleDialog::Confirm(_) => Question::Confirm(message),
                    SimpleDialog::Prompt(prompt) => Question::Text {
                        message,
                        value: text(prompt.current_value()),
                    },
                };
                (question, Open::Dialog(dialog))
            }
            EmbedderControl::SelectElement(element) => {
                let (choices, ids) = choices(&element);
                let question = Question::Choice {
                    area: area(&element),
                    is_multiple: element.allow_select_multiple(),
                    choices,
                };
                (question, Open::Choice(element, ids))
            }
            _ => return None,
        };
        Some((self.insert(Some(id), open), question))
    }

    /// Un permesso da chiedere. Lasciarlo cadere lo nega.
    pub(crate) fn add_permission(&mut self, request: PermissionRequest) -> Option<u32> {
        (self.open.len() < MAX_OPEN).then(|| self.insert(None, Open::Permission(request)))
    }

    fn insert(&mut self, id: Option<EmbedderControlId>, open: Open) -> u32 {
        self.last = self.last.wrapping_add(1);
        self.open.insert(self.last, (id, open));
        self.last
    }

    pub(crate) fn answer(&mut self, number: u32, answer: Answer) {
        // Può essere stata ritirata nel frattempo.
        let Some((_, open)) = self.open.remove(&number) else {
            return;
        };
        match (open, answer) {
            (Open::Dialog(SimpleDialog::Prompt(mut prompt)), Answer::Text(text)) => {
                prompt.set_current_value(&text);
                prompt.confirm();
            }
            (Open::Dialog(dialog), Answer::Confirm) => dialog.confirm(),
            (Open::Dialog(dialog), _) => dialog.dismiss(),
            (Open::Choice(mut element, ids), Answer::Choices(places)) => {
                let chosen = places.iter().filter_map(|place| {
                    let id = ids.get(usize::from(*place))?;
                    *id
                });
                element.select(chosen.collect());
                element.submit();
            }
            (Open::Permission(request), Answer::Confirm) => request.allow(),
            (Open::Permission(request), _) => request.deny(),
            // Resta la scelta di prima.
            (Open::Choice(element, _), _) => element.submit(),
        }
    }

    /// La pagina non aspetta più. Restituisce il numero della domanda, e se era un menu.
    pub(crate) fn withdraw(&mut self, id: EmbedderControlId) -> Option<(u32, bool)> {
        let mut open = self.open.iter();
        let number = *open.find(|(_, (other, _))| *other == Some(id))?.0;
        let (_, open) = self.open.remove(&number)?;
        Some((number, matches!(open, Open::Choice(..))))
    }
}
