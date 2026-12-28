//! Panoramica: anteprime delle finestre del desktop visibile, e passaggio agli altri desktop.
//!
//! La scrivania decide soltanto dove vanno: le disegna il servizio grafico, che è l'unico a conoscerne il contenuto.

use nova_display_protocol::{Desktops, MAX_PREVIEWS, OpenWindow, Previews, Slot};
use nova_ui::View;
use nova_ui::core::{
    ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId, preview_area,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::layers::{BORDER, CLOSE, DESKTOP, WINDOW, desktop_name};
use crate::{Menu, Part, State};

const OVERVIEW: WidgetId = WidgetId::new("panoramica");
/// Apre la panoramica dal menu delle finestre.
pub(crate) const OPEN_OVERVIEW: WidgetId = WidgetId::new("apri-panoramica");
/// Larghezza rispetto all'altezza della maggior parte delle finestre.
const SHAPE: f32 = 1.5;
/// Lato di un'anteprima, al massimo: una finestra sola non deve sembrare aperta.
const MAX_HEIGHT: f32 = 320.0;
const MIN_HEIGHT: f32 = 48.0;

/// Finestre del desktop visibile e loro posto nell'elenco di tutte.
fn windows(state: &State) -> impl Iterator<Item = (u32, &OpenWindow)> {
    let all = (0..).zip(&state.windows);
    all.filter(|(_, window)| window.desktop == state.desktops.current)
}

/// Colonne che danno le anteprime più grandi, e altezza di ciascuna.
fn grid(count: usize, width: f32, height: f32, frame: f32) -> (usize, f32) {
    // Con una finestra sola l'altra colonna resta libera: un riquadro largo quanto lo schermo non le somiglia.
    let sizes = (2..=count.max(2)).map(|columns| {
        let rows = count.div_ceil(columns).max(1) as f32;
        let columns_width = (width - base::SPACE_3 * (columns - 1) as f32) / columns as f32;
        let row_height = (height - base::SPACE_3 * (rows - 1.0)) / rows - frame;
        (columns, row_height.min(columns_width / SHAPE))
    });
    let best = sizes.max_by(|(_, first), (_, second)| first.total_cmp(second));
    let (columns, height) = best.unwrap_or((2, MIN_HEIGHT));
    (columns, height.clamp(MIN_HEIGHT, MAX_HEIGHT).floor())
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme, width: f32, height: f32) -> Layer {
    let area = Rect::new(0.0, 0.0, width, height).inset(BORDER);
    let title = Node::row([
        Node::text("Panoramica", TextRole::Heading),
        Node::spacer(),
        Node::icon_button(CLOSE, "close", "Chiudi la panoramica"),
    ]);
    let Desktops { current, count } = state.desktops;
    let choice = Length::Fixed(120.0 * theme.text_scale.factor());
    let mut desktops: Vec<Node> = (0..count)
        .map(|index| {
            let id = DESKTOP.item(index.into());
            Node::radio(id, desktop_name(index), index == current).width(choice)
        })
        .collect();
    let shown: Vec<(u32, &OpenWindow)> = windows(state).take(MAX_PREVIEWS).collect();
    if !shown.is_empty() && count < Desktops::MAX {
        let id = DESKTOP.item(count.into());
        desktops.push(Node::button(id, "Nuovo desktop", ButtonStyle::Plain));
    }

    let inner = area.inset(base::SPACE_4);
    let line = |text| theme.text(text).line_height;
    // Titolo, desktop e una riga per ciò che non entra, con lo spazio tra loro.
    let control = base::SIZE_CONTROL.max(line(base::TYPE_BODY) + base::SPACE_4);
    let heading = line(base::TYPE_HEADING).max(control);
    let taken = heading + control + line(base::TYPE_CAPTION) + 3.0 * base::SPACE_3;
    let probe = Rect::new(0.0, 0.0, 1000.0, 1000.0);
    let frame = probe.height - preview_area(theme, probe).height;
    let (columns, side) = grid(shown.len(), inner.width, inner.height - taken, frame);

    let mut rows = vec![title, Node::row(desktops).gap(base::SPACE_2)];
    if shown.is_empty() {
        let text = "Nessuna finestra in questo desktop";
        rows.push(Node::text(text, TextRole::Body).secondary());
    }
    for row in shown.chunks(columns) {
        let items = row.iter().map(|(index, window)| {
            let title = match window.title.as_str() {
                "" => "Senza titolo",
                title => title,
            };
            let title = if window.is_minimized {
                format!("{title} (ridotta a icona)")
            } else {
                title.to_owned()
            };
            let is_current = state.current == Some(window.number);
            Node::preview(WINDOW.item(*index), title, side, is_current)
        });
        // L'ultima riga ha le stesse colonne delle altre.
        let empty = (row.len()..columns).map(|_| Node::row([]).width(Length::Fill));
        let items: Vec<Node> = items.chain(empty).collect();
        rows.push(Node::row(items).gap(base::SPACE_3));
    }
    let others = windows(state).count().saturating_sub(MAX_PREVIEWS);
    if others > 0 {
        let text = format!("Altre {others} si raggiungono con Alt+Tab");
        rows.push(Node::text(text, TextRole::Caption).secondary());
    }
    let content = Node::column(rows)
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Panel);
    Layer::new(OVERVIEW, "Panoramica delle finestre", area, content).modality(Modality::Dialog)
}

/// Posto delle anteprime in una parte, date le finestre: posto nell'elenco di tutte e numero.
pub(crate) fn slots(
    state: &mut State,
    part: Part,
    view: &mut View,
    windows: Vec<(u32, u64)>,
) -> Option<Previews> {
    let theme = *view.theme();
    let face = state.face(part);
    let (frame, _) = view.state(&face)?;
    let slots = windows.into_iter().filter_map(|(index, number)| {
        let area = preview_area(&theme, frame.rect(WINDOW.item(index))?);
        Some(Slot {
            number,
            x: area.x.ceil() as u16,
            y: area.y.ceil() as u16,
            width: area.width as u16,
            height: area.height as u16,
            corner: 0,
        })
    });
    Some(Previews::new(slots))
}

impl State {
    /// Dove il servizio deve disegnare le anteprime di una parte, se ne mostra. `view` è la sua schermata.
    pub fn previews(&mut self, part: Part, view: &mut View) -> Option<Previews> {
        match part {
            Part::Peek => return self.peek_previews(view),
            Part::Dock => return self.dock_previews(view),
            _ => {}
        }
        if part != Part::Menu || self.menu != Some(Menu::Overview) {
            return None;
        }
        let shown = windows(self)
            .take(MAX_PREVIEWS)
            .map(|(index, window)| (index, window.number))
            .collect();
        slots(self, part, view, shown)
    }
}
