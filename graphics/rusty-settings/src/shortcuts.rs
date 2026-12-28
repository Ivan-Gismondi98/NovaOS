//! Pagina "Tastiera": le scorciatoie del sistema.

use nova_interaction::{Interaction, Key, Modifiers, Operation};
use nova_preferences::Gestures;
use nova_ui::KeyboardLayout;
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::account::field;
use crate::pages::{RESET, arrange, caption, group, heading, reset, unavailable};
use crate::{Page, Settings};

const SHORTCUT: WidgetId = WidgetId::new("scorciatoia");
const LAYOUT: WidgetId = WidgetId::new("disposizione");
const HELD: WidgetId = WidgetId::new("tasti-tenuti");
pub const KEY: WidgetId = WidgetId::new("tasto-scelto");
const USE: WidgetId = WidgetId::new("usa-scorciatoia");
const REMOVE: WidgetId = WidgetId::new("togli-scorciatoia");
const INITIAL: WidgetId = WidgetId::new("scorciatoia-iniziale");
const CANCEL: WidgetId = WidgetId::new("lascia-scorciatoia");

/// Larghezza in cui i pulsanti stanno affiancati, in punti con il testo al 100%.
const WIDE: f32 = 560.0;

const fn held(control: bool, alt: bool, shift: bool, system: bool) -> Modifiers {
    Modifiers {
        control,
        alt,
        shift,
        system,
    }
}

/// Tasti da tenere premuti. Quelli che le applicazioni usano per sé, come Ctrl da solo, non ci sono.
const HOLDS: [(Modifiers, &str); 4] = [
    (held(false, false, false, true), "Sistema"),
    (held(false, false, true, true), "Maiusc+Sistema"),
    (held(true, false, false, true), "Ctrl+Sistema"),
    (held(true, true, false, false), "Ctrl+Alt"),
];

/// La scorciatoia che l'utente sta scegliendo.
pub(crate) struct Choosing {
    operation: Operation,
    /// Posizione in [`HOLDS`].
    held: usize,
    key: TextEdit,
    error: Option<String>,
}

impl Choosing {
    fn new(operation: Operation) -> Self {
        Self {
            operation,
            held: 0,
            key: TextEdit::default(),
            error: None,
        }
    }

    fn shortcut(&self) -> Option<Interaction> {
        let key = self.key.text().chars().next()?;
        Some(Interaction::shortcut(
            HOLDS[self.held].0,
            Key::Character(key),
        ))
    }
}

/// Identifica la riga di un'operazione, dalla posizione in [`Gestures::shortcuts`].
#[must_use]
pub fn shortcut_id(index: u32) -> WidgetId {
    SHORTCUT.item(index)
}

pub(crate) fn name(shortcut: Option<Interaction>) -> String {
    shortcut.map_or_else(|| "nessuna".into(), Interaction::label)
}

/// La scorciatoia che un'operazione ha nel profilo in uso.
fn initial(gestures: &Gestures, operation: Operation) -> Option<Interaction> {
    Gestures::new(gestures.preset()).shortcut(operation)
}

/// Le scorciatoie cambiate dall'utente, come righe di una modifica.
pub(crate) fn changed(gestures: &Gestures) -> String {
    let operations = Gestures::shortcuts()
        .filter(|operation| gestures.shortcut(*operation) != initial(gestures, *operation));
    operations
        .map(|operation| line(operation, gestures.shortcut(operation)))
        .collect()
}

fn line(operation: Operation, shortcut: Option<Interaction>) -> String {
    let shortcut = shortcut.map_or_else(|| "nessuna".into(), |shortcut| shortcut.to_string());
    format!("tasti = {} {shortcut}\n", operation.name())
}

const LAYOUTS: [(KeyboardLayout, &str); 12] = [
    (KeyboardLayout::Italian, "italiana"),
    (KeyboardLayout::American, "americana"),
    (KeyboardLayout::British, "britannica"),
    (KeyboardLayout::French, "francese"),
    (KeyboardLayout::Spanish, "spagnola"),
    (KeyboardLayout::German, "tedesca"),
    (KeyboardLayout::Polish, "polacca"),
    (KeyboardLayout::Greek, "greca"),
    (KeyboardLayout::Russian, "russa"),
    (KeyboardLayout::Ukrainian, "ucraina"),
    (KeyboardLayout::Hebrew, "ebraica"),
    (KeyboardLayout::Arabic, "araba"),
];

/// Quali caratteri producono i tasti.
fn layouts(gestures: &Gestures, theme: &ResolvedTheme, width: f32) -> Node {
    let layouts = (0..).zip(LAYOUTS).map(|(index, (layout, _))| {
        Node::radio(
            LAYOUT.item(index),
            layout.label(),
            layout == gestures.keyboard(),
        )
    });
    group([
        heading("Disposizione dei tasti"),
        arrange(layouts.collect(), theme, width),
        caption(
            "Vale per tutte le tastiere collegate, finché usi il computer. La schermata di accesso parte da quella \
             italiana e ha un pulsante per cambiarla. Con quelle che non hanno le lettere latine Ctrl+Sistema+Spazio, \
             o il pulsante nella barra, passa a queste e torna indietro.",
        ),
    ])
}

/// L'elenco delle scorciatoie.
fn list(gestures: &Gestures) -> Node {
    let mut rows = vec![
        heading("Scorciatoie da tastiera"),
        caption("Funzionano in ogni finestra. Premine una per cambiarla."),
    ];
    rows.extend((0..).zip(Gestures::shortcuts()).map(|(index, operation)| {
        let shortcut = name(gestures.shortcut(operation));
        Node::row([Node::button(
            shortcut_id(index),
            format!("{}: {shortcut}", operation.label()),
            ButtonStyle::Secondary,
        )
        .width(Length::Fill)])
    }));
    group(rows)
}

impl Settings {
    pub(crate) fn show_shortcuts(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let Some(gestures) = &self.gestures else {
            return unavailable();
        };
        self.show_choosing(gestures, theme, width)
            .unwrap_or_else(|| {
                vec![
                    layouts(gestures, theme, width),
                    list(gestures),
                    caption(
                        "Ctrl+Alt+Esc riporta alle scorciatoie iniziali fino alla fine della sessione. Ctrl+Alt+Canc \
                         blocca sempre lo schermo, Ctrl+Sistema+Invio accende e spegne il lettore dello schermo. \
                         Queste tre non si cambiano.",
                    ),
                    reset(),
                ]
            })
    }

    /// `None` se l'utente non sta scegliendo una scorciatoia.
    fn show_choosing(
        &self,
        gestures: &Gestures,
        theme: &ResolvedTheme,
        width: f32,
    ) -> Option<Vec<Node>> {
        let choosing = self.choosing.as_ref()?;
        let operation = choosing.operation;
        let current = gestures.shortcut(operation);
        let initial = initial(gestures, operation);
        let holds = (0..).zip(HOLDS).map(|(index, (_, name))| {
            Node::radio(HELD.item(index), name, choosing.held == index as usize)
        });
        let chosen = choosing.shortcut();
        let mut buttons = vec![
            Node::button(
                USE,
                chosen.map_or_else(
                    || "Usa questa".into(),
                    |shortcut| format!("Usa {}", shortcut.label()),
                ),
                ButtonStyle::Primary,
            )
            .disabled(chosen.is_none()),
        ];
        if current.is_some() {
            buttons.push(Node::button(
                REMOVE,
                "Togli la scorciatoia",
                ButtonStyle::Secondary,
            ));
        }
        if current != initial {
            buttons.push(Node::button(
                INITIAL,
                format!("Torna a {}", name(initial)),
                ButtonStyle::Secondary,
            ));
        }
        buttons.push(Node::button(CANCEL, "Annulla", ButtonStyle::Secondary));
        // Su una riga stanno solo in una finestra larga.
        let buttons = if width < WIDE * theme.text_scale.factor() {
            let rows = buttons.into_iter().map(|button| Node::row([button]));
            Node::column(rows.collect::<Vec<_>>())
        } else {
            Node::row(buttons)
        }
        .gap(base::SPACE_2);
        Some(vec![
            group([
                heading(operation.label()),
                caption(format!("Scorciatoia in uso: {}.", name(current))),
                heading("Tasti da tenere premuti"),
                arrange(holds.collect(), theme, width),
                field(
                    KEY,
                    "Lettera o cifra",
                    &choosing.key,
                    choosing.error.clone(),
                    theme.text_scale.factor(),
                ),
            ]),
            buttons,
        ])
    }

    fn change_shortcut(&mut self, operation: Operation, shortcut: Option<Interaction>) {
        let Some(gestures) = &self.gestures else {
            return;
        };
        let other = shortcut
            .and_then(|shortcut| gestures.user_of(shortcut))
            .filter(|other| *other != operation);
        let problem = match (shortcut, other) {
            (Some(shortcut), Some(other)) => Some(format!(
                "{} apre già «{}». Scegli un altro tasto, o cambia prima quella.",
                shortcut.label(),
                other.label()
            )),
            _ if self.change_gestures(&line(operation, shortcut)) => None,
            _ => Some("La scelta non è stata salvata.".into()),
        };
        match (&mut self.choosing, problem) {
            (Some(choosing), Some(problem)) => choosing.error = Some(problem),
            _ => self.choosing = None,
        }
    }

    /// Falso se l'azione non riguarda le scorciatoie.
    pub(crate) fn act_on_shortcuts(&mut self, action: &Action) -> bool {
        if self.page != Page::Keyboard {
            return false;
        }
        if let (Action::Edit(KEY, command), Some(choosing)) = (action, &mut self.choosing) {
            // Un solo carattere: quello nuovo prende il posto del precedente.
            match command {
                EditCommand::Insert(key) => {
                    let key = key.to_ascii_lowercase();
                    if key.is_ascii_alphanumeric() {
                        choosing.key = TextEdit::default();
                        choosing.key.apply(EditCommand::Insert(key));
                    }
                }
                command => {
                    choosing.key.apply(*command);
                }
            }
            choosing.error = None;
            return true;
        }
        let id = match action {
            Action::Submit(KEY) => USE,
            Action::Activate(id) => *id,
            _ => return false,
        };
        if id == RESET {
            let changes = Gestures::shortcuts()
                .filter_map(|operation| {
                    let gestures = self.gestures.as_ref()?;
                    let initial = initial(gestures, operation);
                    (gestures.shortcut(operation) != initial).then(|| line(operation, initial))
                })
                .collect::<String>();
            self.change_gestures(&format!("{changes}tastiera = italiana\n"));
            return true;
        }
        let layout = (0..).zip(LAYOUTS);
        if let Some((_, (_, name))) = layout
            .into_iter()
            .find(|(index, _)| id == LAYOUT.item(*index))
        {
            self.change_gestures(&format!("tastiera = {name}"));
            return true;
        }
        let row = (0..).zip(Gestures::shortcuts());
        if let Some((_, operation)) = row.into_iter().find(|(index, _)| id == shortcut_id(*index)) {
            self.choosing = Some(Choosing::new(operation));
            self.scroll = 0.0;
            return true;
        }
        let Some(choosing) = &mut self.choosing else {
            return false;
        };
        let operation = choosing.operation;
        if let Some(index) = (0..HOLDS.len()).find(|index| id == HELD.item(*index as u32)) {
            choosing.held = index;
            choosing.error = None;
        } else if id == USE {
            if let Some(shortcut) = choosing.shortcut() {
                self.change_shortcut(operation, Some(shortcut));
            }
        } else if id == REMOVE {
            self.change_shortcut(operation, None);
        } else if id == INITIAL {
            let gestures = self.gestures.as_ref();
            let initial = gestures.and_then(|gestures| initial(gestures, operation));
            self.change_shortcut(operation, initial);
        } else if id == CANCEL {
            self.choosing = None;
        } else {
            return false;
        }
        true
    }
}
