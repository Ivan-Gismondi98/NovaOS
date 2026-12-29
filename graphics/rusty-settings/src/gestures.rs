//! Pagina "Interazione e gesti".
//!
//! Mostra solo ciò che ha già un effetto. Ogni scelta vale subito, e Ctrl+Alt+Esc riporta al profilo Standard anche se
//! mouse e gesti non si possono più usare.

use std::ops::RangeInclusive;

use nova_interaction::{Button, Interaction, Operation, Preset, Warning};
use nova_preferences::{Error, Gestures, POINTER_SPEEDS, PRESS_TIMES};
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, WidgetId};
use nova_ui::theme::ResolvedTheme;

use crate::Settings;
use crate::pages::{RESET, adjust, arrange, caption, group, heading, reset, unavailable};
use crate::{own_gestures, profiles, shortcuts};

const PROFILE: WidgetId = WidgetId::new("profilo");
const NATURAL_SCROLL: WidgetId = WidgetId::new("scorrimento-naturale");
const SIMPLE: WidgetId = WidgetId::new("solo-gesti-semplici");
pub(crate) const DOUBLE_CLICK: WidgetId = WidgetId::new("doppio-clic");
const TRIAL: WidgetId = WidgetId::new("prova-clic");
const TIMES: WidgetId = WidgetId::new("durate");
const MOVEMENT: WidgetId = WidgetId::new("movimento");
const GESTURE: WidgetId = WidgetId::new("gesto");
const TITLE_CLICK: WidgetId = WidgetId::new("clic-sul-titolo");
const PRESS: WidgetId = WidgetId::new("pressione");
const POINTER: WidgetId = WidgetId::new("velocita-puntatore");
const LONGER: WidgetId = WidgetId::new("pressione-lunga");
const LONGER_TIME: WidgetId = WidgetId::new("tempo-pressione-lunga");
const PRESS_TIME: WidgetId = WidgetId::new("tempo-pressione");
const OPERATION: WidgetId = WidgetId::new("operazione");
/// In una sola applicazione: fare ciò che il gesto fa altrove.
const AS_ELSEWHERE: WidgetId = WidgetId::new("operazione-come-altrove");
pub(crate) const BACK: WidgetId = WidgetId::new("gesti-indietro");

/// Profilo, nome nel file e nome per l'utente.
const PROFILES: [(Preset, &str, &str); 4] = [
    (Preset::Standard, "standard", "Standard"),
    (Preset::MacosLike, "macos", "macOS-like"),
    (Preset::Touch, "tocco", "Touch"),
    (Preset::Minimal, "minimo", "Minimal"),
];

/// Operazioni che si possono assegnare a un gesto.
const OPERATIONS: [Operation; 19] = [
    Operation::Nothing,
    Operation::Search,
    Operation::ClipboardHistory,
    Operation::Launcher,
    Operation::NextWindow,
    Operation::MaximizeWindow,
    Operation::FullScreen,
    Operation::MinimizeWindow,
    Operation::CloseWindow,
    Operation::Notifications,
    Operation::QuickControls,
    Operation::Settings,
    Operation::TopBar,
    Operation::PreviousDesktop,
    Operation::NextDesktop,
    Operation::WindowOverview,
    Operation::TileLeft,
    Operation::TileRight,
    Operation::EditMode,
];

/// Millisecondi tra i due clic: valori del cursore e passo.
const FASTEST: u32 = 200;
const SLOWEST: u32 = 1500;
const CLICK_STEP: u32 = 50;
/// Millisecondi di una pressione prolungata: passo del cursore.
const PRESS_STEP: u32 = 500;
/// Indica la pressione prolungata sul dock e sulla barra, qualunque sia la sua durata.
const LONG_PRESS: Interaction = Interaction::Hold(3);
/// Continuando a premere.
const LONGER_PRESS: Interaction = Interaction::Hold(4);
/// Percentuali con cui adattare tempi e movimenti: valori dei cursori e passo.
const ADAPTED: RangeInclusive<u16> = 100..=500;
const PERCENT_STEP: u16 = 25;

/// Su cui provare il doppio clic.
pub(crate) const TRIAL_TEXT: &str = "Fai doppio clic su una parola";

/// Identifica il pulsante di un gesto, dalla posizione in [`Gestures::swipes`].
#[must_use]
pub fn gesture_id(index: u32) -> WidgetId {
    GESTURE.item(index)
}

/// Identifica il pulsante della pressione prolungata sul dock e sulla barra.
#[must_use]
pub fn press_id() -> WidgetId {
    PRESS
}

/// Identifica un profilo: Standard, macOS-like, Touch e Minimal.
#[must_use]
pub fn profile_id(index: u32) -> WidgetId {
    PROFILE.item(index)
}

/// Identifica il pulsante di un clic sul titolo, dalla posizione in [`Gestures::title_clicks`].
#[must_use]
pub fn title_click_id(index: u32) -> WidgetId {
    TITLE_CLICK.item(index)
}

/// Nome di un profilo del sistema per l'utente.
pub(crate) fn preset_name(preset: Preset) -> &'static str {
    let found = PROFILES.iter().find(|(known, ..)| *known == preset);
    found.map_or("", |(.., name)| name)
}

/// Nome di ciò a cui si assegna un'operazione.
pub(crate) fn name(interaction: Interaction) -> String {
    let click = match interaction {
        Interaction::Click { button, .. } => button,
        LONG_PRESS => return "Pressione prolungata".into(),
        LONGER_PRESS => return "Continuando a premere".into(),
        gesture => return capitalized(&gesture.label()),
    };
    match click {
        Button::Middle => "Clic centrale sul titolo".into(),
        Button::Right => "Clic destro sul titolo".into(),
        _ => "Doppio clic sul titolo".into(),
    }
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// Ciò che l'utente deve sapere sulle proprie scelte.
fn warnings(gestures: &Gestures) -> Vec<Node> {
    let Ok(engine) = gestures.engine() else {
        return Vec::new();
    };
    let warnings = engine.profile().warnings().into_iter();
    let texts = warnings.filter_map(|warning| match warning {
        Warning::NoAlternative(operation) => Some(format!(
            "«{}» si raggiunge solo con un gesto: non ha un tasto o un pulsante.",
            operation.label()
        )),
        // Riguardano clic e pressioni, che qui non si assegnano.
        Warning::Hidden(_) | Warning::IdleDoubleClick => None,
    });
    texts.map(caption).collect()
}

impl Settings {
    pub(crate) fn show_gestures(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let Some(gestures) = &self.gestures else {
            return unavailable();
        };
        if let Some(gesture) = self.assigning {
            return self.show_assignment(gestures, gesture);
        }
        if let Some(nodes) = self.show_own_gestures(gestures) {
            return nodes;
        }
        if let Some(nodes) = self.show_profiles(gestures, theme) {
            return nodes;
        }
        let (longer, more) = gestures.longer_press();
        let assistance = gestures.assistance();
        let profiles = (0..).zip(PROFILES).map(|(index, (preset, _, name))| {
            Node::radio(PROFILE.item(index), name, preset == gestures.preset())
        });
        let titles = (0..).zip(Gestures::title_clicks()).map(|(index, click)| {
            let operation = gestures.title_operation(click).label();
            Node::row([Node::button(
                title_click_id(index),
                format!("{}: {operation}", name(click)),
                ButtonStyle::Secondary,
            )
            .width(Length::Fill)])
        });
        let mut nodes = vec![
            group([
                heading("Profilo"),
                arrange(profiles.collect(), theme, width),
                caption(if gestures.is_customized() {
                    "Hai cambiato qualcosa. Scegliere un altro profilo toglie le modifiche."
                } else {
                    "Un profilo assegna insieme clic, scorrimento e gesti. Poi puoi cambiarne i dettagli."
                }),
                profiles::open_button(),
            ]),
            group([
                heading("Mouse"),
                Node::switch(
                    NATURAL_SCROLL,
                    "Scorrimento naturale",
                    gestures.natural_scroll(),
                ),
                caption("Il contenuto segue il verso della rotellina, come su un telefono."),
                percentage(
                    POINTER,
                    "Velocità del puntatore",
                    gestures.pointer_speed(),
                    &POINTER_SPEEDS,
                    theme,
                    width,
                ),
                adjust(
                    "Tempo del doppio clic",
                    Node::slider(
                        DOUBLE_CLICK,
                        "Tempo del doppio clic",
                        click_position(gestures.double_click()),
                    )
                    .value_text(seconds(gestures.double_click())),
                    theme,
                    width,
                ),
                caption("Serve sul titolo delle finestre e per scegliere una parola in un testo."),
                Node::field(TRIAL, "Prova del doppio clic", TRIAL_TEXT, &self.trial),
                caption(match self.trial.selected() {
                    "" => "Provalo qui.".into(),
                    chosen => format!("Hai scelto «{chosen}»."),
                }),
            ]),
            group(
                [heading("Titolo delle finestre")]
                    .into_iter()
                    .chain(titles)
                    .chain([caption(
                        "Il clic sinistro porta davanti la finestra e la sposta: non si cambia.",
                    )])
                    .collect::<Vec<_>>(),
            ),
            group([
                heading("Dock e barra"),
                press_button(PRESS, LONG_PRESS, gestures.press_operation()),
                press_slider(
                    PRESS_TIME,
                    "Tempo della pressione",
                    gestures.press_time(),
                    gestures.presses().next().is_none(),
                    theme,
                    width,
                ),
                press_button(LONGER, LONGER_PRESS, longer),
                press_slider(
                    LONGER_TIME,
                    "Tempo in più",
                    more,
                    longer == Operation::Nothing,
                    theme,
                    width,
                ),
                caption(
                    "Tieni premuto il mouse o un dito su un punto del dock o della barra: se continuare porta ad altro, accanto compare che cosa succede rilasciando. Per annullare sposta il puntatore.",
                ),
            ]),
            group([
                heading("Tempi e movimenti"),
                percentage(
                    TIMES,
                    "Durata delle pressioni",
                    assistance.time_percent,
                    &ADAPTED,
                    theme,
                    width,
                ),
                caption(
                    "Per chi ha bisogno di più tempo. Allunga la pressione prolungata e, in proporzione, il doppio clic.",
                ),
                percentage(
                    MOVEMENT,
                    "Movimento tollerato",
                    assistance.movement_percent,
                    &ADAPTED,
                    theme,
                    width,
                ),
                caption(
                    "Per chi non tiene ferma la mano: un clic resta un clic anche se il puntatore si sposta un po'.",
                ),
            ]),
        ];
        let mut rows = vec![
            heading("Gesti sullo schermo tattile"),
            Node::switch(
                SIMPLE,
                "Solo gesti semplici",
                gestures.assistance().simple_only,
            ),
            caption(
                "Per chi non può usare più dita insieme: i gesti con tre o quattro dita non fanno nulla.",
            ),
        ];
        rows.extend((0..).zip(Gestures::swipes()).map(|(index, gesture)| {
            let operation = gestures.operation(gesture).label();
            let title = name(gesture);
            // Il nome intero serve a chi ascolta lo schermo, e a chi legge resta una riga sola.
            Node::row([Node::button(
                gesture_id(index),
                format!("{title}: {operation}"),
                ButtonStyle::Secondary,
            )
            .disabled(gestures.assistance().simple_only)
            .width(Length::Fill)])
        }));
        rows.extend(warnings(gestures));
        nodes.push(group(rows));
        nodes.push(self.show_changed_applications(gestures));
        nodes.push(caption(
            "Ctrl+Alt+Esc riporta al profilo Standard fino alla fine della sessione, anche senza mouse.",
        ));
        nodes.push(reset());
        nodes
    }

    /// Chiede una modifica e, se riesce, la mostra. Falso se non è riuscita.
    pub(crate) fn change_gestures(&mut self, text: &str) -> bool {
        let Some(changed) = self.gestures.as_ref().map(|current| current.changed(text)) else {
            self.read_gestures();
            return false;
        };
        let changed = match changed {
            Ok(changed) => changed,
            Err(Error::Length) => {
                self.problem = Some(
                    "Hai cambiato troppi gesti e scorciatoie: riportane qualcuno a quello iniziale."
                        .into(),
                );
                return false;
            }
            Err(_) => return false,
        };
        // Trascinare un cursore produce molti valori uguali.
        if self.gestures.as_ref() == Some(&changed) {
            return true;
        }
        match self.services.change_gestures(text) {
            Ok(()) => {
                self.problem = None;
                self.gestures = Some(changed);
                true
            }
            Err(problem) => {
                self.problem = Some(problem);
                false
            }
        }
    }

    pub(crate) fn read_gestures(&mut self) {
        match self.services.gestures() {
            Ok(gestures) => {
                self.gestures = Some(gestures);
                self.problem = None;
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_gestures(&mut self, action: &Action) -> bool {
        let id = match action {
            Action::SetValue(DOUBLE_CLICK, value) => {
                self.change_gestures(&format!("doppio-clic = {}", click_time(*value)));
                return true;
            }
            Action::SetValue(id @ (PRESS_TIME | LONGER_TIME), value) => {
                let name = if *id == PRESS_TIME {
                    "tempo-pressione"
                } else {
                    "tempo-pressione-lunga"
                };
                self.change_gestures(&format!("{name} = {}", press_time(*value)));
                return true;
            }
            Action::SetValue(id @ (TIMES | MOVEMENT | POINTER), value) => {
                let (name, range) = match *id {
                    TIMES => ("durate", &ADAPTED),
                    MOVEMENT => ("movimento", &ADAPTED),
                    _ => ("velocita-puntatore", &POINTER_SPEEDS),
                };
                self.change_gestures(&format!("{name} = {}%", percent(*value, range)));
                return true;
            }
            // Le parole si scelgono e basta.
            Action::Edit(TRIAL, command) => {
                if !matches!(
                    command,
                    EditCommand::Insert(_) | EditCommand::Backspace | EditCommand::Delete
                ) {
                    self.trial.apply(*command);
                }
                return true;
            }
            Action::Activate(id) if self.page == crate::Page::Gestures => *id,
            _ => return false,
        };
        if self.act_on_own_gestures(id) {
            return true;
        }
        let switch = |is_on: bool| if is_on { "spento" } else { "attivo" };
        if id == RESET {
            // Anche le scelte di accessibilità di questa pagina. Le scorciatoie sono di un'altra.
            let own = self.gestures.as_ref().map(shortcuts::changed);
            self.change_gestures(&format!(
                "profilo = standard\ndurate = 100%\nmovimento = 100%\nvelocita-puntatore = 100%\nsolo-gesti-semplici = spento\n{}",
                own.unwrap_or_default()
            ));
        } else if id == BACK {
            // Dalla scelta dell'operazione si torna ai gesti dell'applicazione, e da lì alla pagina.
            if self.assigning.take().is_none() {
                self.own_gestures = own_gestures::View::Closed;
            }
            self.scroll = 0.0;
        } else if id == AS_ELSEWHERE {
            if let (Some(gesture), Some(application)) = (self.assigning, self.own_application()) {
                self.change_gestures(&own_gestures::choice(application, gesture, "come-altrove"));
            }
        } else if id == PRESS || id == LONGER {
            self.assigning = Some(if id == PRESS {
                LONG_PRESS
            } else {
                LONGER_PRESS
            });
            self.scroll = 0.0;
        } else if id == NATURAL_SCROLL || id == SIMPLE {
            let Some(gestures) = &self.gestures else {
                return true;
            };
            let text = if id == SIMPLE {
                let value = switch(gestures.assistance().simple_only);
                format!("solo-gesti-semplici = {value}")
            } else {
                format!(
                    "scorrimento-naturale = {}",
                    switch(gestures.natural_scroll())
                )
            };
            self.change_gestures(&text);
        } else if let Some((_, (_, name, _))) = (0..)
            .zip(PROFILES)
            .find(|(index, _)| id == PROFILE.item(*index))
        {
            self.change_gestures(&format!("profilo = {name}"));
        } else if let Some((_, gesture)) = (0..)
            .zip(Gestures::swipes())
            .find(|(index, _)| id == gesture_id(*index))
        {
            self.assigning = Some(gesture);
            self.scroll = 0.0;
        } else if let Some((_, click)) = (0..)
            .zip(Gestures::title_clicks())
            .find(|(index, _)| id == title_click_id(*index))
        {
            self.assigning = Some(click);
            self.scroll = 0.0;
        } else if let Some((_, operation)) = (0..)
            .zip(OPERATIONS)
            .find(|(index, _)| id == OPERATION.item(*index))
        {
            if let Some(gesture) = self.assigning {
                let operation = operation.name();
                self.change_gestures(&match gesture {
                    _ if let Some(application) = self.own_application() => {
                        own_gestures::choice(application, gesture, operation)
                    }
                    LONG_PRESS => format!("pressione = {operation}"),
                    LONGER_PRESS => format!("pressione-lunga = {operation}"),
                    Interaction::Click { .. } => format!("titolo = {gesture} {operation}"),
                    _ => format!("gesto = {gesture} {operation}"),
                });
            }
        } else {
            return false;
        }
        true
    }
}

impl Settings {
    /// Le operazioni che un gesto può chiedere, ovunque o nell'applicazione scelta.
    fn show_assignment(&self, gestures: &Gestures, gesture: Interaction) -> Vec<Node> {
        let Some(application) = self.own_application() else {
            return assign(gestures, gesture);
        };
        let own = gestures.own_operation(application, gesture);
        let elsewhere = own_gestures::as_elsewhere(gestures, gesture);
        let mut choices = vec![Node::radio(
            AS_ELSEWHERE,
            capitalized(&elsewhere),
            own.is_none(),
        )];
        choices.extend(operations(gesture, own));
        let title = self.title_of(application);
        vec![
            group([
                heading(&format!("{} in {title}", name(gesture))),
                Node::column(choices),
            ]),
            caption("La scelta vale subito, con le dita sulla finestra di quell'applicazione."),
            done(),
        ]
    }
}

/// Le operazioni che un gesto può chiedere.
fn assign(gestures: &Gestures, gesture: Interaction) -> Vec<Node> {
    let (current, place) = match gesture {
        LONG_PRESS => (gestures.press_operation(), "sul dock o sulla barra"),
        LONGER_PRESS => (gestures.longer_press().0, "sul dock o sulla barra"),
        Interaction::Click { .. } => (
            gestures.title_operation(gesture),
            "sul titolo di questa finestra",
        ),
        _ => (gestures.operation(gesture), "sullo schermo tattile"),
    };
    vec![
        group([
            heading(&name(gesture)),
            Node::column(operations(gesture, Some(current)).collect::<Vec<_>>()),
        ]),
        caption(format!("La scelta vale subito: puoi provarla {place}.")),
        done(),
    ]
}

fn done() -> Node {
    Node::row([Node::button(BACK, "Fatto", ButtonStyle::Primary)])
}

/// `current` è quella scelta adesso.
fn operations(gesture: Interaction, current: Option<Operation>) -> impl Iterator<Item = Node> {
    let operations = (0..)
        .zip(OPERATIONS)
        .filter(move |(_, operation)| match gesture {
            LONG_PRESS | LONGER_PRESS => {
                Gestures::press_operations().any(|allowed| allowed == *operation)
            }
            Interaction::Click { .. } => {
                Gestures::title_operations().any(|allowed| allowed == *operation)
            }
            // Edit Mode modifica ciò che si tiene premuto.
            _ => *operation != Operation::EditMode,
        });
    operations.map(move |(index, operation)| {
        Node::radio(
            OPERATION.item(index),
            operation.label(),
            Some(operation) == current,
        )
    })
}

fn press_button(id: WidgetId, press: Interaction, operation: Operation) -> Node {
    let label = format!("{}: {}", name(press), operation.label());
    Node::row([Node::button(id, label, ButtonStyle::Secondary).width(Length::Fill)])
}

fn press_slider(
    id: WidgetId,
    label: &str,
    time: u32,
    is_disabled: bool,
    theme: &ResolvedTheme,
    width: f32,
) -> Node {
    let slider = Node::slider(id, label, press_position(time))
        .value_text(seconds(time))
        .disabled(is_disabled);
    adjust(label, slider, theme, width)
}

/// Un cursore ha poco posto per il valore: `1,30 s` ci sta, `1300 ms` no.
pub(crate) fn seconds(milliseconds: u32) -> String {
    format!("{},{:02} s", milliseconds / 1000, milliseconds % 1000 / 10)
}

fn percentage(
    id: WidgetId,
    label: &str,
    percent: u16,
    range: &RangeInclusive<u16>,
    theme: &ResolvedTheme,
    width: f32,
) -> Node {
    let (least, most) = (*range.start(), *range.end());
    let position = f32::from(percent.clamp(least, most) - least) / f32::from(most - least);
    let slider = Node::slider(id, label, position).value_text(format!("{percent}%"));
    adjust(label, slider, theme, width)
}

fn percent(position: f32, range: &RangeInclusive<u16>) -> u16 {
    let (least, most) = (*range.start(), *range.end());
    let steps = (most - least) / PERCENT_STEP;
    least + PERCENT_STEP * (position.clamp(0.0, 1.0) * f32::from(steps)).round() as u16
}

fn press_position(time: u32) -> f32 {
    let (least, most) = (*PRESS_TIMES.start(), *PRESS_TIMES.end());
    (time.clamp(least, most) - least) as f32 / (most - least) as f32
}

fn press_time(position: f32) -> u32 {
    let (least, most) = (*PRESS_TIMES.start(), *PRESS_TIMES.end());
    let steps = (most - least) / PRESS_STEP;
    least + PRESS_STEP * (position.clamp(0.0, 1.0) * steps as f32).round() as u32
}

fn click_position(time: u32) -> f32 {
    let time = time.clamp(FASTEST, SLOWEST);
    (time - FASTEST) as f32 / (SLOWEST - FASTEST) as f32
}

fn click_time(position: f32) -> u32 {
    let steps = (SLOWEST - FASTEST) / CLICK_STEP;
    FASTEST + CLICK_STEP * (position.clamp(0.0, 1.0) * steps as f32).round() as u32
}
