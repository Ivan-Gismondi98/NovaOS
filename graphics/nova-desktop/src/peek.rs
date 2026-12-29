//! Anteprime delle finestre di un'applicazione, accanto alla sua icona nel dock: vedere la ADR 0255.
//!
//! Compaiono quando il mouse resta sull'icona. Come nella panoramica, le disegna il servizio grafico.

use std::time::Duration;

use nova_display_protocol::{EventKind, OpenWindow, Point, Previews};
use nova_ui::View;
use nova_ui::core::{Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::layers::{BORDER, WINDOW, desktop_name, margins};
use crate::overview::slots;
use crate::{Command, Part, State};

/// Pannello con le anteprime delle finestre di un'applicazione.
pub const PEEK: WidgetId = WidgetId::new("anteprime");

/// Quanto il puntatore resta su un'icona prima che il pannello compaia.
const DELAY: Duration = Duration::from_millis(500);
/// Tempo per andare dall'icona al pannello, o per tornarci.
const GRACE: Duration = Duration::from_millis(300);
/// Quanto si attende che una finestra si chiuda. Poi si mostra: forse chiede se salvare.
const PATIENCE: Duration = Duration::from_secs(2);
/// Anteprime insieme, al massimo.
const MAX_WINDOWS: usize = 6;
/// Larghezza di un'anteprima con il suo spazio, e altezza dell'immagine.
const WIDTH: f32 = 200.0;
const HEIGHT: f32 = 122.0;

/// Pulsante che chiude la finestra con questo numero.
const SHUT: WidgetId = WidgetId::new("chiudi-finestra");

/// Elemento del dock e il suo centro, in punti dall'angolo della superficie del dock.
#[derive(Clone, Debug)]
pub(crate) struct Icon {
    /// Nome dell'applicazione. Vuoto per il launcher.
    pub(crate) name: String,
    pub(crate) spot: (f32, f32),
}

#[derive(Debug, Default)]
pub(crate) struct Peek {
    /// Sotto al mouse, e da quando.
    pointed: Option<Icon>,
    since: Duration,
    /// Ultimo posto del mouse nel dock, e se da allora si è mosso davvero: il servizio lo ripete anche dopo un tocco.
    position: Option<Point>,
    has_moved: bool,
    /// L'utente ha premuto l'icona, o ha davanti una finestra: finché non ne indica un'altra il pannello non torna.
    is_dismissed: bool,
    open: Option<Icon>,
    /// Il mouse è sul pannello.
    is_inside: bool,
    /// Quando il pannello si chiude, se il mouse non torna.
    end: Option<Duration>,
    /// Icona del dock scelta con la tastiera.
    focused: Option<Icon>,
    /// Il pannello è aperto dalla tastiera, che deve ancora arrivarci o c'è già.
    keyboard: Option<Reach>,
    /// Finestre a cui si è chiesto di chiudersi, e fino a quando si attende.
    closing: Vec<(u64, Duration)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Wanted,
    Asked,
}

impl Peek {
    fn close(&mut self) {
        self.open = None;
        self.is_inside = false;
        self.end = None;
        self.keyboard = None;
    }
}

impl State {
    /// Icona accanto a cui sta il pannello, se è aperto.
    pub(crate) fn peeked(&self) -> Option<&Icon> {
        self.peek.open.as_ref()
    }

    pub(crate) fn close_peek(&mut self) {
        self.peek.close();
    }

    /// Finché l'utente non indica un'altra icona, il pannello non torna davanti alle finestre.
    fn dismiss_peek(&mut self) {
        self.peek.is_dismissed = true;
        self.peek.has_moved = false;
    }

    /// Il dock è cambiato: le sue icone possono essersi spostate.
    pub(crate) fn forget_peek(&mut self) {
        self.peek = Peek {
            closing: std::mem::take(&mut self.peek.closing),
            ..Peek::default()
        };
    }

    /// Il mouse indica questo elemento del dock, o nessuno.
    pub(crate) fn peek_at(&mut self, icon: Option<Icon>) {
        // Anche la tastiera indica un elemento, ma apre il pannello solo con una freccia.
        let icon = icon.filter(|_| self.is_pointer_in_dock());
        let name = |icon: &Option<Icon>| icon.as_ref().map(|icon| icon.name.clone());
        let is_same = name(&icon) == name(&self.peek.pointed);
        self.peek.pointed = icon;
        if is_same {
            return;
        }
        self.peek.since = self.now;
        self.peek.is_dismissed &= !self.peek.has_moved;
        if self.peek.open.is_none() {
            return;
        }
        match self.peek.pointed.clone() {
            // Con il pannello aperto non si attende di nuovo.
            Some(icon) if self.windows_of(&icon.name).next().is_some() => {
                self.peek.open = Some(icon);
                self.peek.end = None;
            }
            Some(_) => self.close_peek(),
            None if !self.peek.is_inside => self.peek.end = Some(self.now + GRACE),
            None => {}
        }
    }

    /// La tastiera è su questo elemento del dock, o su nessuno.
    pub(crate) fn focus_at(&mut self, icon: Option<Icon>) {
        self.peek.focused = icon;
    }

    /// Mostra le finestre dell'applicazione scelta con la tastiera, che passa al pannello.
    pub(crate) fn enter_peek(&mut self) {
        let icon = self.peek.focused.clone();
        let icon = icon.filter(|icon| self.windows_of(&icon.name).next().is_some());
        if self.menu.is_none() && icon.is_some() {
            self.close_peek();
            self.peek.open = icon;
            self.peek.keyboard = Some(Reach::Wanted);
        }
    }

    /// Vero se la tastiera deve passare adesso a questa parte, appena aperta.
    pub fn takes_keyboard(&mut self, part: Part) -> bool {
        let is_wanted = part == Part::Peek && self.peek.keyboard == Some(Reach::Wanted);
        if is_wanted {
            self.peek.keyboard = Some(Reach::Asked);
        }
        is_wanted
    }

    /// La tastiera ha aperto il pannello.
    pub(crate) fn is_peek_called(&self) -> bool {
        self.peek.keyboard.is_some()
    }

    /// Torna al dock, se il pannello è stato aperto da lì con la tastiera.
    pub(crate) fn leave_peek(&mut self) -> bool {
        let is_called = self.is_peek_called();
        self.close_peek();
        if is_called {
            self.commands.push(Command::TakeKeyboard(Part::Dock));
        }
        is_called
    }

    /// Chiede a una finestra di chiudersi, se `id` è il suo pulsante.
    pub(crate) fn shut(&mut self, id: WidgetId) -> bool {
        let mut windows = self.windows.iter();
        let Some(window) = windows.find(|window| id == shut(window)) else {
            return false;
        };
        let number = window.number;
        self.commands.push(Command::AskToClose(number));
        self.closed(number);
        self.peek.closing.push((number, self.now + PATIENCE));
        true
    }

    pub(crate) fn closed(&mut self, number: u64) {
        self.peek.closing.retain(|(closing, _)| *closing != number);
    }

    /// Porta davanti le finestre che non si sono chiuse.
    fn show_unclosed(&mut self) {
        let closing = &mut self.peek.closing;
        let late = closing.iter().find(|(_, end)| *end <= self.now);
        let Some((number, _)) = late.copied() else {
            return;
        };
        closing.retain(|(_, end)| *end > self.now);
        self.close_peek();
        self.dismiss_peek();
        self.commands.push(Command::Activate(number));
    }

    /// Un evento del dock o del pannello.
    pub(crate) fn peek_event(&mut self, part: Part, event: EventKind) {
        match (part, event) {
            (
                Part::Dock,
                EventKind::PointerButton {
                    is_pressed: true, ..
                }
                | EventKind::Touch { .. },
            ) => {
                self.close_peek();
                self.dismiss_peek();
            }
            (Part::Dock, EventKind::PointerMoved { position, .. }) => {
                self.peek.has_moved = self.peek.position != Some(position);
                self.peek.position = Some(position);
            }
            (Part::Dock, EventKind::PointerLeft) => self.peek.position = None,
            (Part::Peek, EventKind::PointerMoved { .. }) if self.peek.open.is_some() => {
                self.peek.is_inside = true;
                self.peek.end = None;
            }
            (Part::Peek, EventKind::PointerLeft) if self.peek.open.is_some() => {
                self.peek.is_inside = false;
                if self.peek.pointed.is_none() {
                    self.peek.end = Some(self.now + GRACE);
                }
            }
            _ => {}
        }
    }

    /// Apre e chiude il pannello con il passare del tempo.
    pub(crate) fn update_peek(&mut self) {
        self.show_unclosed();
        if self.menu.is_some() {
            self.close_peek();
            self.peek.since = self.now;
            return;
        }
        let is_empty = |icon: &Icon| self.windows_of(&icon.name).next().is_none();
        if self.peek.end.is_some_and(|end| end <= self.now)
            || self.peek.open.as_ref().is_some_and(is_empty)
        {
            self.leave_peek();
        }
        if self.peek_start().is_some_and(|start| start <= self.now) {
            self.peek.open.clone_from(&self.peek.pointed);
        }
    }

    /// Quando il pannello compare, se il mouse resta dov'è.
    fn peek_start(&self) -> Option<Duration> {
        let peek = &self.peek;
        if self.menu.is_some() || peek.is_dismissed || peek.open.is_some() {
            return None;
        }
        self.windows_of(&peek.pointed.as_ref()?.name).next()?;
        Some(peek.since + DELAY)
    }

    /// Quando il pannello compare o scompare.
    pub(crate) fn peek_change(&self) -> Option<Duration> {
        let closing = self.peek.closing.iter().map(|(_, end)| *end);
        closing.chain(self.peek_start().or(self.peek.end)).min()
    }

    /// Finestre di un'applicazione e il loro posto nell'elenco di tutte, dall'ultima usata.
    fn windows_of(&self, name: &str) -> impl Iterator<Item = (u32, &OpenWindow)> {
        (0..).zip(&self.windows).filter(move |(_, window)| {
            let mut running = self.running.iter();
            running.any(|(id, running)| *id == window.application && running == name)
        })
    }

    /// Finestre nel pannello, e quante altre non ci entrano.
    fn peek_windows(&self, theme: &ResolvedTheme) -> (Vec<(u32, &OpenWindow)>, usize) {
        let Some(icon) = self.peeked() else {
            return (Vec::new(), 0);
        };
        let left = f32::from(margins(self, theme).left);
        let free = self.width - left - 2.0 * (base::SPACE_4 + base::SPACE_2);
        let limit = ((free + base::SPACE_2) / (WIDTH + base::SPACE_2)) as usize;
        let mut windows: Vec<_> = self.windows_of(&icon.name).collect();
        let others = windows.split_off(windows.len().min(limit.clamp(1, MAX_WINDOWS)));
        // Nell'ordine in cui sono state aperte: non cambiano posto quando se ne usa una.
        windows.sort_unstable_by_key(|(_, window)| window.number);
        (windows, others.len())
    }

    /// Dove il servizio deve disegnare le anteprime. `view` è la schermata del pannello.
    pub(crate) fn peek_previews(&mut self, view: &mut View) -> Option<Previews> {
        let theme = *view.theme();
        let (windows, _) = self.peek_windows(&theme);
        let shown: Vec<_> = (windows.iter())
            .map(|(index, window)| (*index, window.number))
            .collect();
        slots(self, Part::Peek, view, shown)
    }
}

fn shut(window: &OpenWindow) -> WidgetId {
    SHUT.item(window.number as u32)
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let icon = state.peeked()?;
    let title = &state.installed[state.find(&icon.name)?].title;
    let (windows, others) = state.peek_windows(theme);
    let detail = |window: &OpenWindow| {
        let desktop = desktop_name(window.desktop);
        match (
            window.is_minimized,
            window.desktop == state.desktops.current,
        ) {
            (true, true) => "Ridotta a icona".into(),
            (true, false) => format!("Ridotta a icona, {desktop}"),
            (false, true) => String::new(),
            (false, false) => desktop,
        }
    };
    let count = windows.len() as f32;
    let items = windows.into_iter().map(|(index, window)| {
        let name = match window.title.as_str() {
            "" => title,
            name => name,
        };
        let is_current = state.current == Some(window.number);
        let preview = Node::preview(WINDOW.item(index), name, HEIGHT, is_current);
        let mut foot = Vec::new();
        let detail = detail(window);
        if !detail.is_empty() {
            foot.push(Node::text(detail, TextRole::Caption).secondary());
        }
        foot.push(Node::spacer());
        foot.push(Node::icon_button(
            shut(window),
            "close",
            format!("Chiudi {name}"),
        ));
        Node::column([preview, Node::row(foot)]).width(Length::Fixed(WIDTH))
    });
    let items = Node::row(items.collect::<Vec<_>>()).gap(base::SPACE_2);
    let mut rows = vec![items];
    if others > 0 {
        let text = format!("Altre {others} nella panoramica");
        rows.push(Node::text(text, TextRole::Caption).secondary());
    }
    let content = Node::column(rows)
        .gap(base::SPACE_1)
        .padding(base::SPACE_2)
        .surface(Surface::Panel);
    let width = count * WIDTH + (count - 1.0).max(0.0) * base::SPACE_2 + 2.0 * base::SPACE_2;
    let area = Rect::new(BORDER, BORDER, width, 0.0);
    Some(Layer::new(PEEK, "Finestre aperte", area, content))
}
