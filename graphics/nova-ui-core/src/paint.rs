use nova_theme::{Color, QuickTile, ResolvedTheme, RunningIndicator, Shadow, base};

use crate::frame::{
    Element, ICON, LIST_ICON, PlacedLayer, RADIO_SIZE, SWITCH_HEIGHT, SWITCH_WIDTH, TILE_ICON,
    dock_badge, grid_text_top, icon_factor, list_text_left, preview_area, radio_text_left, style,
    tile_face, tile_text_top,
};
use crate::grid::whole;
use crate::node::Kind;
use crate::text::Writing;
use crate::{
    Availability, Bitmap, ButtonStyle, Cell, Command, Frame, Grid, GridCursorShape, Interaction,
    LayerColor, Paint, Rect, Scene, Surface, TextRole,
};

const HOVER: f32 = 0.08;
const PRESSED: f32 = 0.16;
const DISABLED: f32 = 0.45;
/// Diametro dei punti di ridimensionamento.
const HANDLE: f32 = 12.0;
/// Lato di un simbolo rispetto al posto dell'icona di una riga.
const SYMBOL: f32 = 0.625;

const FOCUS_DISTANCE: f32 = base::SIZE_FOCUS_GAP + base::SIZE_FOCUS_RING;

impl Frame {
    /// Traduce la schermata in operazioni di disegno.
    pub fn paint(&self, interaction: &Interaction) -> Scene {
        let mut painter = Painter {
            theme: &self.theme,
            interaction,
            scene: Scene::default(),
        };
        let mut start = 0;
        for (index, layer) in self.layers.iter().enumerate() {
            let count = self.elements[start..]
                .iter()
                .take_while(|element| element.layer == index)
                .count();
            painter.layer(layer, &self.elements[start..start + count]);
            start += count;
        }
        painter.scene
    }
}

/// Spessore di un anello.
const RING_WIDTH: f32 = 4.0;

/// Binario di un cursore, a sinistra del valore scritto.
pub(crate) fn slider_track(theme: &ResolvedTheme, rect: Rect) -> Rect {
    let value_width = 40.0 * theme.text_scale.factor();
    let knob = base::SIZE_SLIDER_KNOB;
    Rect::new(
        rect.x + knob / 2.0,
        rect.y + (base::SIZE_HIT_MIN - base::SIZE_SLIDER_TRACK) / 2.0,
        (rect.width - value_width - knob).max(1.0),
        base::SIZE_SLIDER_TRACK,
    )
}

/// Spessore del cursore di un campo.
const CARET: f32 = 1.5;
/// Spazio per il cursore dopo l'ultimo carattere di un campo.
const CARET_SPACE: f32 = 2.0;

/// Testo di un campo.
pub(crate) struct FieldText {
    pub(crate) visible: Rect,
    /// Parte nascosta a sinistra. Negativa quando il testo comincia più a destra.
    pub(crate) scroll: f32,
}

/// `rect` è il riquadro del campo, senza i messaggi sotto.
pub(crate) fn field_text(theme: &ResolvedTheme, element: &Element, rect: Rect) -> FieldText {
    let mut x = rect.x + base::SPACE_3;
    if let Kind::Field { icon: Some(_), .. } = element.kind {
        x += ICON * icon_factor(theme) + base::SPACE_2;
    }
    let visible = Rect::new(x, rect.y, rect.right() - base::SPACE_3 - x, rect.height);
    let caret = element.field.caret;
    // Il testo scorre quanto basta per tenere visibile il cursore. Quello che si scrive da destra a sinistra
    // comincia dal bordo destro.
    let scroll = match element.field.rtl_width {
        Some(width) => (width + CARET_SPACE - visible.width).min(caret - CARET_SPACE),
        None => (caret + CARET_SPACE - visible.width).max(0.0),
    };
    FieldText { visible, scroll }
}

impl Element {
    fn is_in_view(&self) -> bool {
        self.clip.is_none_or(|clip| {
            let visible = clip.intersection(self.rect);
            visible.width > 0.0 && visible.height > 0.0
        })
    }
}

struct Painter<'a> {
    theme: &'a ResolvedTheme,
    interaction: &'a Interaction,
    scene: Scene,
}

impl Painter<'_> {
    fn push(&mut self, command: Command) {
        self.scene.commands.push(command);
    }

    fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.push(Command::Fill {
            rect,
            radius,
            paint: Paint::Solid(color),
        });
    }

    fn stroke(&mut self, rect: Rect, radius: f32, color: Color) {
        let width = if self.theme.increased_contrast {
            2.0
        } else {
            1.0
        };
        self.push(Command::Stroke {
            rect,
            radius,
            width,
            color,
        });
    }

    fn icon(&mut self, name: &'static str, rect: Rect, color: Option<Color>) {
        self.push(Command::Icon { name, rect, color });
    }

    fn text(&mut self, text: &str, x: f32, y: f32, role: TextRole, color: Color) {
        if !text.is_empty() {
            self.push(Command::Text {
                text: text.into(),
                x,
                y,
                style: style(self.theme, role),
                color,
            });
        }
    }

    fn line_height(&self, role: TextRole) -> f32 {
        style(self.theme, role).line_height
    }

    fn glow(&mut self, rect: Rect, radius: f32, color: Color) {
        let strength = self.theme.theme.glow;
        if strength > 0.0 {
            self.push(Command::Shadow {
                rect,
                radius,
                shadow: Shadow {
                    color: color.with_opacity(strength),
                    offset_x: 0.0,
                    offset_y: 0.0,
                    blur: 14.0,
                    spread: 0.0,
                },
            });
        }
    }

    fn layer(&mut self, layer: &PlacedLayer, elements: &[Element]) {
        let surface = elements.first().map_or(Surface::None, |e| e.surface);
        let radius = self.layer_surface(layer, surface);
        // Le icone che crescono escono dal dock, davanti al suo bordo.
        let is_open = elements
            .iter()
            .any(|element| matches!(element.kind, Kind::DockItem { zoom: Some(_), .. }));
        let border = self.theme.theme.colors.border.with_opacity(0.75);
        let has_border = !matches!(surface, Surface::None | Surface::Bar);
        if !is_open {
            self.push(Command::PushClip {
                rect: layer.rect,
                radius,
            });
        } else if has_border {
            self.stroke(layer.rect, radius, border);
        }
        let mut clip = None;
        for (index, element) in elements.iter().enumerate() {
            if element.clip != clip {
                if clip.is_some() {
                    self.push(Command::PopClip);
                }
                clip = element.clip;
                if let Some(rect) = clip {
                    self.push(Command::PushClip { rect, radius: 0.0 });
                }
            }
            if !element.is_in_view() {
                continue;
            }
            // La superficie della radice è già stata disegnata.
            if index > 0 && element.surface != Surface::None {
                self.section(element);
            }
            self.element(element);
        }
        if clip.is_some() {
            self.push(Command::PopClip);
        }
        if !is_open {
            self.push(Command::PopClip);
            // Per ultimo: titolo e barra laterale arrivano fino al bordo.
            if has_border {
                self.stroke(layer.rect, radius, border);
            }
        }
        // Il contorno del focus può uscire dal livello, quindi si disegna senza ritaglio.
        if self.interaction.focus_visible()
            && let Some(focused) = elements
                .iter()
                .find(|e| e.id.is_some() && e.id == self.interaction.focus())
            // Una griglia ha il proprio cursore, e una pagina mostra da sé ciò che è in uso.
            && !matches!(focused.kind, Kind::Grid { .. } | Kind::Page { .. })
        {
            // In una zona scorrevole il contorno ne esce al massimo quanto dal componente.
            let clip = focused.clip.map(|clip| clip.inset(-FOCUS_DISTANCE));
            if let Some(rect) = clip {
                self.push(Command::PushClip { rect, radius: 0.0 });
            }
            if focused.is_in_view() {
                self.focus_ring(focused);
            }
            if clip.is_some() {
                self.push(Command::PopClip);
            }
        }
    }

    fn layer_surface(&mut self, layer: &PlacedLayer, surface: Surface) -> f32 {
        let theme = &self.theme.theme;
        let colors = theme.colors;
        let (radius, opacity, blur, shadow, color) = match surface {
            Surface::None | Surface::TitleBar | Surface::Sidebar => return 0.0,
            Surface::Window => (
                base::RADIUS_XL,
                theme.materials.window,
                base::BLUR_WINDOW,
                Some(if layer.active {
                    theme.shadows.window
                } else {
                    theme.shadows.panel
                }),
                colors.surface,
            ),
            Surface::Panel | Surface::Card => (
                base::RADIUS_XL,
                theme.materials.panel,
                base::BLUR_PANEL,
                Some(theme.shadows.panel),
                colors.panel,
            ),
            Surface::Dock => (
                theme.dock_radius,
                theme.materials.panel,
                base::BLUR_PANEL,
                Some(theme.shadows.panel),
                colors.panel,
            ),
            Surface::Bar => (0.0, theme.materials.bar, base::BLUR_BAR, None, colors.bar),
        };
        // Sotto l'opacità del tema il contrasto non è garantito.
        let minimum = layer
            .style
            .color
            .map_or(opacity, |color| opacity.max(color.minimum_opacity(theme)));
        let opacity = layer.style.opacity.unwrap_or(minimum).clamp(minimum, 1.0);
        let radius = layer.style.radius.unwrap_or(radius);
        let color = match layer.style.color {
            None => color,
            Some(LayerColor::Panel) => colors.panel,
            Some(LayerColor::Window) => colors.surface,
            Some(LayerColor::TitleBar) => colors.titlebar,
        };
        let rect = layer.rect;
        if let Some(shadow) = shadow {
            self.push(Command::Shadow {
                rect,
                radius,
                shadow,
            });
        }
        if surface == Surface::Dock {
            self.glow(rect, radius, colors.accent_alt.with_opacity(0.5));
        }
        // Il materiale solido evita del tutto la sfocatura, che è l'operazione più costosa.
        if opacity < 1.0 {
            self.push(Command::Backdrop { rect, radius, blur });
        }
        self.fill(rect, radius, color.with_opacity(opacity));
        radius
    }

    fn section(&mut self, element: &Element) {
        let colors = self.theme.theme.colors;
        let color = match element.surface {
            Surface::TitleBar => colors.titlebar,
            Surface::Sidebar => colors.sidebar,
            _ => return self.card(element.rect),
        };
        let tint = self.theme.theme.materials.tint;
        self.fill(element.rect, 0.0, color.with_opacity(tint));
    }

    fn card(&mut self, rect: Rect) {
        let colors = self.theme.theme.colors;
        self.fill(rect, base::RADIUS_LG, colors.surface_raised);
        self.stroke(rect, base::RADIUS_LG, self.quiet_border());
    }

    /// Bordo decorativo: diventa pieno solo con il contrasto elevato.
    fn quiet_border(&self) -> Color {
        let border = self.theme.theme.colors.control_border;
        if self.theme.increased_contrast {
            border
        } else {
            border.with_opacity(0.35)
        }
    }

    fn focus_ring(&mut self, element: &Element) {
        let distance = FOCUS_DISTANCE;
        let radius = match element.kind {
            Kind::Slider { .. } | Kind::Switch { .. } => base::RADIUS_SM,
            _ => base::RADIUS_MD,
        };
        // Il messaggio di un campo sta sotto al riquadro, fuori dal contorno.
        let below = match element.kind {
            Kind::Field { .. } if !element.status.is_empty() => {
                self.status_height(element) + base::SPACE_1
            }
            _ => 0.0,
        };
        let mut rect = Rect {
            height: element.rect.height - below,
            ..element.rect
        };
        if let Kind::DockItem {
            zoom: Some(zoom), ..
        } = element.kind
        {
            rect = zoom.applied(rect);
        }
        self.push(Command::Stroke {
            rect: rect.inset(-distance),
            radius: radius + distance,
            width: base::SIZE_FOCUS_RING,
            color: self.theme.theme.colors.link,
        });
    }

    /// Velo sopra al componente quando il puntatore è sopra o preme.
    fn feedback(&mut self, element: &Element, rect: Rect, radius: f32) {
        if !element.accepts_input() {
            return;
        }
        let strength = if self.interaction.is_pressed(element.id) {
            PRESSED
        } else if self.interaction.is_hovered(element.id) {
            HOVER
        } else {
            return;
        };
        let color = self.theme.theme.colors.text.with_opacity(strength);
        self.fill(rect, radius, color);
    }

    fn element(&mut self, element: &Element) {
        let colors = self.theme.theme.colors;
        let rect = element.rect;
        let fade = |color: Color| {
            if element.disabled {
                color.with_opacity(DISABLED)
            } else {
                color
            }
        };
        let icon_size = ICON * icon_factor(self.theme);
        let body = self.line_height(TextRole::Body);
        match &element.kind {
            Kind::Container(_) => {}
            Kind::Scroll { .. } => {
                if let Some(thumb) = element.scroll_thumb() {
                    let strength = if self.interaction.is_dragged(element.id) {
                        0.9
                    } else {
                        0.6
                    };
                    let color = colors.control_border.with_opacity(strength);
                    self.fill(thumb, thumb.width / 2.0, color);
                }
            }
            Kind::Separator => self.fill(rect, 0.0, self.quiet_border()),
            Kind::Image { bitmap, .. } => self.push(Command::Image {
                bitmap: bitmap.clone(),
                rect,
            }),
            Kind::Grid { grid, cell, .. } => self.grid(rect, grid, *cell),
            Kind::Page { picture, scale, .. } => {
                if let Some(picture) = picture {
                    self.page(rect, picture, *scale);
                }
            }
            Kind::Icon { icon, colored, .. } => {
                self.icon(icon, rect, (!colored).then_some(colors.text));
            }
            Kind::Ring { share, .. } => self.ring(rect, *share),
            Kind::Text {
                role, secondary, ..
            } => {
                let color = if *secondary {
                    colors.text_secondary
                } else {
                    colors.text
                };
                let height = self.line_height(*role);
                for (index, line) in element.lines.iter().enumerate() {
                    self.text(line, rect.x, rect.y + index as f32 * height, *role, color);
                }
            }
            Kind::Button {
                icon,
                icon_only,
                style: kind,
                ..
            } => self.button(element, *icon, *icon_only, *kind),
            Kind::Switch { on, .. } => {
                let factor = icon_factor(self.theme);
                let (width, height) = (SWITCH_WIDTH * factor, SWITCH_HEIGHT * factor);
                let row = rect.height - self.status_height(element);
                self.text(
                    &element.lines[0],
                    rect.x,
                    rect.y + (row - body) / 2.0,
                    TextRole::Body,
                    fade(colors.text),
                );
                let track = Rect::new(
                    rect.right() - width,
                    rect.y + (row - height) / 2.0,
                    width,
                    height,
                );
                self.toggle(element, track, *on);
                self.status(element, rect.x, rect.y + row);
            }
            Kind::Radio {
                sample, selected, ..
            } => {
                self.feedback(element, rect, base::RADIUS_MD);
                let row = rect.height - self.status_height(element);
                let size = RADIO_SIZE * icon_factor(self.theme);
                let area = Rect::new(rect.x + base::SPACE_2, rect.y, size, row);
                let circle = area.centered(size, size);
                self.fill(circle, size / 2.0, fade(colors.field));
                self.stroke(circle, size / 2.0, fade(colors.control_border));
                if *selected {
                    // La scelta si riconosce dal cerchio interno, non solo dal colore.
                    let inner = circle.inset(size / 4.0);
                    self.fill(inner, size / 4.0, fade(colors.accent));
                }
                if let Some(sample) = sample {
                    let left = circle.right() + base::SPACE_2;
                    let area = Rect::new(left, circle.y, size, size);
                    self.fill(area, base::RADIUS_SM, fade(*sample));
                    self.stroke(area, base::RADIUS_SM, fade(colors.control_border));
                }
                self.text(
                    &element.lines[0],
                    rect.x + radio_text_left(self.theme, sample.is_some()),
                    rect.y + (row - body) / 2.0,
                    TextRole::Body,
                    fade(colors.text),
                );
                self.status(element, rect.x, rect.y + row);
            }
            Kind::Tile { icon, on, .. } => self.tile(element, icon, *on),
            Kind::Slider { value, .. } => self.slider(element, *value),
            Kind::Field {
                edit, icon, error, ..
            } => self.field(element, edit.text().is_empty(), *icon, error.is_some()),
            Kind::NavItem { icon, selected, .. } => {
                if *selected {
                    self.fill(rect, base::RADIUS_MD, colors.selection);
                }
                self.feedback(element, rect, base::RADIUS_MD);
                let tint = if *selected { colors.text } else { colors.link };
                let x = rect.x + base::SPACE_2;
                let row = Rect::new(x, rect.y, icon_size, rect.height);
                self.icon(icon, row.centered(icon_size, icon_size), Some(fade(tint)));
                self.text(
                    &element.lines[0],
                    x + icon_size + base::SPACE_3,
                    rect.y + (rect.height - body) / 2.0,
                    if *selected {
                        TextRole::Label
                    } else {
                        TextRole::Body
                    },
                    fade(colors.text),
                );
            }
            Kind::MenuItem { shortcut, .. } => {
                let row = rect.height - self.status_height(element);
                self.feedback(element, rect, base::RADIUS_SM);
                let x = rect.x + base::SPACE_3;
                self.text(
                    &element.lines[0],
                    x,
                    rect.y + (row - body) / 2.0,
                    TextRole::Body,
                    fade(colors.text),
                );
                if shortcut.is_some() {
                    // Le scorciatoie sono allineate a sinistra in una colonna fissa.
                    let caption = self.line_height(TextRole::Caption);
                    let width = 64.0 * self.theme.text_scale.factor();
                    self.text(
                        &element.lines[1],
                        rect.right() - width,
                        rect.y + (row - caption) / 2.0,
                        TextRole::Caption,
                        fade(colors.text_secondary),
                    );
                }
                self.status(element, x, rect.y + row - 4.0);
            }
            Kind::Preview { selected, .. } => {
                if *selected {
                    self.push(Command::Stroke {
                        rect,
                        radius: base::RADIUS_MD,
                        width: 2.0,
                        color: colors.accent,
                    });
                }
                self.feedback(element, rect, base::RADIUS_MD);
                // Fa risaltare un'immagine più piccola, o dello stesso colore del pannello.
                let area = preview_area(self.theme, rect);
                self.fill(area, base::RADIUS_MD, colors.text.with_opacity(0.1));
                let y = rect.bottom() - base::SPACE_2 - self.line_height(TextRole::Caption);
                self.centered_text(&element.lines[0], rect, y, fade(colors.text));
            }
            Kind::GridItem {
                icon,
                size,
                initial,
                selected,
                ..
            } => {
                if *selected {
                    self.fill(rect, base::RADIUS_MD, colors.selection);
                }
                self.feedback(element, rect, base::RADIUS_MD);
                let size_scaled = size * icon_factor(self.theme);
                let area = Rect::new(rect.x, rect.y + base::SPACE_1, rect.width, size_scaled);
                let area = area.centered(size_scaled, size_scaled);
                self.icon(icon, area, None);
                self.initial(initial.as_deref(), area);
                let mut y = rect.y + grid_text_top(self.theme, *size);
                for line in &element.lines {
                    self.centered_text(line, rect, y, fade(colors.text));
                    y += self.line_height(TextRole::Caption);
                }
            }
            Kind::ListItem {
                icon,
                initial,
                picture,
                is_symbol,
                selected,
                ..
            } => {
                if *selected == Some(true) {
                    self.fill(rect, base::RADIUS_MD, colors.selection);
                }
                self.feedback(element, rect, base::RADIUS_MD);
                let size = LIST_ICON * icon_factor(self.theme);
                let area = Rect::new(rect.x + base::SPACE_2, rect.y, size, rect.height);
                let area = area.centered(size, size);
                if let Some(bitmap) = picture {
                    let (width, height) = (f32::from(bitmap.width()), f32::from(bitmap.height()));
                    let scale = size / width.max(height);
                    self.push(Command::Image {
                        bitmap: bitmap.clone(),
                        rect: area.centered(width * scale, height * scale),
                    });
                } else if *is_symbol {
                    let size = size * SYMBOL;
                    let color = fade(colors.text);
                    self.icon(icon, area.centered(size, size), Some(color));
                } else {
                    self.icon(icon, area, None);
                    self.initial(initial.as_deref(), area);
                }
                let x = rect.x + list_text_left(self.theme);
                let caption = self.line_height(TextRole::Caption);
                let details = element.lines.get(1);
                let height = body + details.map_or(0.0, |_| caption);
                let y = rect.y + (rect.height - height) / 2.0;
                self.text(&element.lines[0], x, y, TextRole::Body, fade(colors.text));
                if let Some(detail) = details {
                    let color = fade(colors.text_secondary);
                    self.text(detail, x, y + body, TextRole::Caption, color);
                }
            }
            Kind::DockItem {
                icon,
                size,
                initial,
                is_window: true,
                ..
            } => {
                self.feedback(element, rect.inset(-4.0), base::RADIUS_LG);
                // Si riconosce anche una finestra dello stesso colore del dock.
                self.fill(rect, base::RADIUS_MD, colors.text.with_opacity(0.1));
                self.push(Command::Stroke {
                    rect,
                    radius: base::RADIUS_MD,
                    width: 1.0,
                    color: colors.text.with_opacity(0.3),
                });
                let badge = dock_badge(rect, *size);
                self.icon(icon, badge, None);
                self.initial(initial.as_deref(), badge);
            }
            Kind::DockItem {
                icon,
                initial,
                running,
                zoom,
                ..
            } => {
                let rest = rect;
                let rect = zoom.map_or(rest, |zoom| zoom.applied(rest));
                // Mentre cresce, l'icona indicata si riconosce già.
                if zoom.is_none() || self.interaction.is_pressed(element.id) {
                    self.feedback(element, rect.inset(-4.0), base::RADIUS_LG);
                }
                match zoom {
                    Some(zoom) if zoom.factor > 1.0 => self.push(Command::ScaledIcon {
                        name: icon,
                        rect,
                        side: rest.width * zoom.largest,
                    }),
                    _ => self.icon(icon, rest, None),
                }
                self.initial(initial.as_deref(), rect);
                if *running {
                    self.running_indicator(rect);
                }
            }
            Kind::Grip { selected, .. } => self.grip(rect, *selected),
        }
    }

    fn page(&mut self, area: Rect, picture: &Bitmap, scale: f32) {
        // Un pixel dell'immagine cade su uno dello schermo, e nessuno resta a metà sul bordo.
        let place = |start: f32| whole(start * scale + 0.5) / scale;
        let (x, y) = (place(area.x), place(area.y));
        self.push(Command::PushClip {
            rect: Rect::new(
                x,
                y,
                place(area.x + area.width) - x,
                place(area.y + area.height) - y,
            ),
            radius: 0.0,
        });
        self.push(Command::Image {
            bitmap: picture.clone(),
            rect: Rect::new(
                x,
                y,
                f32::from(picture.width()) / scale,
                f32::from(picture.height()) / scale,
            ),
        });
        self.push(Command::PopClip);
    }

    fn grid(&mut self, area: Rect, grid: &Grid, cell: Cell) {
        let place = |row: usize, column: u16, cells: u16| {
            Rect::new(
                area.x + f32::from(column) * cell.width,
                area.y + row as f32 * cell.height,
                f32::from(cells) * cell.width,
                cell.height,
            )
        };
        self.push(Command::PushClip {
            rect: area,
            radius: 0.0,
        });
        for (row, runs) in grid.rows.iter().enumerate() {
            for run in runs {
                if let Some(color) = run.background {
                    self.fill(place(row, run.column, run.cells), 0.0, color);
                }
            }
        }
        if let Some(cursor) = grid.cursor {
            let rect = place(usize::from(cursor.row), cursor.column, cursor.cells);
            match cursor.shape {
                GridCursorShape::Block => self.fill(rect, 0.0, cursor.color),
                GridCursorShape::Outline => self.push(Command::Stroke {
                    rect,
                    radius: 0.0,
                    width: 1.0,
                    color: cursor.color,
                }),
                GridCursorShape::Underline => {
                    let line = Rect::new(rect.x, rect.bottom() - 2.0, rect.width, 2.0);
                    self.fill(line, 0.0, cursor.color);
                }
                GridCursorShape::Bar => {
                    self.fill(
                        Rect::new(rect.x, rect.y, 2.0, rect.height),
                        0.0,
                        cursor.color,
                    );
                }
            }
        }
        for (row, runs) in grid.rows.iter().enumerate() {
            let writing = Writing::of(runs.iter().flat_map(|run| run.text.chars()));
            for run in runs {
                let rect = place(row, run.column, run.cells);
                let line = |share: f32| Rect {
                    y: rect.y + whole(cell.height * share + 0.5),
                    height: 1.0,
                    ..rect
                };
                if run.is_underlined {
                    self.fill(line(0.88), 0.0, run.color);
                }
                if run.is_struck {
                    self.fill(line(0.55), 0.0, run.color);
                }
                if run.text.chars().any(|character| character != ' ') {
                    self.push(Command::Cells {
                        text: run.text.clone(),
                        rect,
                        cell,
                        is_bold: run.is_bold,
                        wide: run.is_wide.then_some(writing),
                        color: run.color,
                    });
                }
            }
        }
        self.push(Command::PopClip);
    }

    /// Lettera sopra a un'icona generica. Cresce con l'icona, non con il testo.
    fn initial(&mut self, initial: Option<&str>, icon: Rect) {
        let Some(initial) = initial else {
            return;
        };
        let factor = icon.width / base::SIZE_DOCK_ICON;
        let mut style = base::TYPE_TITLE;
        style.size *= factor;
        style.line_height *= factor;
        let y = icon.y + (icon.height - style.line_height) / 2.0;
        self.push(Command::CenteredText {
            text: initial.into(),
            rect: Rect::new(icon.x, y, icon.width, style.line_height),
            style,
            color: Color::WHITE,
        });
    }

    fn grip(&mut self, rect: Rect, selected: bool) {
        let colors = self.theme.theme.colors;
        let outline = rect.inset(HANDLE / 2.0);
        self.push(Command::Stroke {
            rect: outline,
            radius: base::RADIUS_MD,
            width: if selected { 2.0 } else { 1.0 },
            color: if selected {
                colors.link
            } else {
                colors.control_border
            },
        });
        if selected {
            for x in [outline.x, outline.right()] {
                let handle = Rect::new(x, outline.center().y, 0.0, 0.0).inset(-HANDLE / 2.0);
                self.fill(handle, HANDLE / 2.0, colors.accent_on);
                self.fill(handle.inset(2.0), HANDLE / 2.0 - 2.0, colors.accent);
            }
        }
    }

    fn running_indicator(&mut self, icon: Rect) {
        let color = self.theme.theme.colors.link;
        let center = icon.center().x;
        let y = icon.bottom() + 3.0;
        match self.theme.theme.running_indicator {
            RunningIndicator::Dot => self.fill(Rect::new(center - 2.5, y, 5.0, 5.0), 2.5, color),
            RunningIndicator::Line => {
                let line = Rect::new(center - 14.0, y + 2.0, 28.0, 3.0);
                self.glow(line, 1.5, color);
                self.fill(line, 1.5, color);
            }
        }
    }

    fn button(
        &mut self,
        element: &Element,
        icon: Option<&'static str>,
        icon_only: bool,
        kind: ButtonStyle,
    ) {
        let colors = self.theme.theme.colors;
        let status = self.status_height(element);
        let rect = Rect {
            height: element.rect.height - status,
            ..element.rect
        };
        let opacity = if element.disabled { DISABLED } else { 1.0 };
        let foreground = match kind {
            ButtonStyle::Primary => {
                self.fill(rect, base::RADIUS_MD, colors.accent.with_opacity(opacity));
                colors.accent_on
            }
            ButtonStyle::Secondary => {
                self.fill(
                    rect,
                    base::RADIUS_MD,
                    colors.surface_raised.with_opacity(opacity),
                );
                colors.text
            }
            ButtonStyle::Plain => colors.text,
        }
        .with_opacity(opacity);
        self.feedback(element, rect, base::RADIUS_MD);
        if kind != ButtonStyle::Plain {
            let border = colors.control_border.with_opacity(opacity);
            self.stroke(rect, base::RADIUS_MD, border);
        }
        let size = ICON * icon_factor(self.theme);
        if icon_only {
            if let Some(name) = icon {
                self.icon(name, rect.centered(size, size), Some(foreground));
            }
            return;
        }
        let mut x = rect.x + base::SPACE_4;
        if let Some(name) = icon {
            let row = Rect::new(x, rect.y, size, rect.height);
            self.icon(name, row.centered(size, size), Some(foreground));
            x += size + base::SPACE_2;
        }
        let y = rect.y + (rect.height - self.line_height(TextRole::Label)) / 2.0;
        self.text(&element.lines[0], x, y, TextRole::Label, foreground);
        self.status(element, rect.x, rect.bottom());
    }

    fn toggle(&mut self, element: &Element, track: Rect, on: bool) {
        let colors = self.theme.theme.colors;
        let radius = track.height / 2.0;
        let unavailable = matches!(element.availability, Availability::Unavailable(_));
        let active = on && !unavailable;
        let opacity = if element.disabled || unavailable {
            DISABLED
        } else {
            1.0
        };
        let (fill, knob) = if active {
            self.glow(track, radius, colors.accent.with_opacity(opacity));
            (colors.accent, colors.accent_on)
        } else {
            (colors.field, colors.control_border)
        };
        self.fill(track, radius, fill.with_opacity(opacity));
        self.feedback(element, track, radius);
        self.stroke(track, radius, colors.control_border.with_opacity(opacity));
        // Lo stato si riconosce dalla posizione, non solo dal colore.
        let size = track.height - 6.0;
        let x = if active {
            track.right() - size - 3.0
        } else {
            track.x + 3.0
        };
        self.fill(
            Rect::new(x, track.y + 3.0, size, size),
            size / 2.0,
            knob.with_opacity(opacity),
        );
    }

    fn tile(&mut self, element: &Element, icon: &'static str, on: bool) {
        let theme = &self.theme.theme;
        let colors = theme.colors;
        let kind = theme.quick_tile;
        let face = tile_face(self.theme, element.rect);
        let radius = match kind {
            QuickTile::CircleOutside => face.height / 2.0,
            QuickTile::TileInside => base::RADIUS_LG,
            QuickTile::TileOutside => base::RADIUS_MD,
        };
        let unavailable = matches!(element.availability, Availability::Unavailable(_));
        let active = on && !unavailable;
        // In Deep Blue il testo sta dentro al riquadro: serve il colore di selezione, su cui
        // il testo resta leggibile.
        let (fill, foreground) = match (active, kind) {
            (true, QuickTile::TileInside) => (colors.selection, colors.text),
            (true, _) => (colors.accent, colors.accent_on),
            (false, _) => (colors.surface_raised, colors.text),
        };
        if active {
            self.glow(face, radius, colors.accent);
        }
        self.fill(face, radius, fill);
        self.feedback(element, face, radius);
        let border = if active {
            colors.link
        } else {
            colors.control_border
        };
        self.stroke(face, radius, border);

        let size = TILE_ICON * icon_factor(self.theme);
        let icon_area = match kind {
            QuickTile::TileInside => Rect::new(face.x, face.y + base::SPACE_3, face.width, size),
            _ => face,
        };
        let tint = if unavailable {
            colors.text_secondary
        } else {
            foreground
        };
        let place = icon_area.centered(size, size);
        self.icon(icon, place, Some(tint));

        let caption = self.line_height(TextRole::Caption);
        let mut y = element.rect.y + tile_text_top(self.theme);
        for (line, color) in
            element
                .lines
                .iter()
                .map(|line| (line, colors.text))
                .chain(element.status.iter().map(|line| {
                    let color = match element.availability {
                        Availability::Error(_) => colors.danger,
                        // Sul riquadro selezionato il testo secondario non è verificato.
                        _ if active && kind == QuickTile::TileInside => colors.text,
                        _ => colors.text_secondary,
                    };
                    (line, color)
                }))
        {
            self.centered_text(line, element.rect, y, color);
            y += caption;
        }
    }

    /// Il centro dipende dalla larghezza del testo, che conosce chi disegna: la scena la
    /// riceve come rettangolo.
    fn centered_text(&mut self, line: &str, rect: Rect, y: f32, color: Color) {
        self.push(Command::CenteredText {
            text: line.into(),
            rect: Rect::new(rect.x, y, rect.width, self.line_height(TextRole::Caption)),
            style: style(self.theme, TextRole::Caption),
            color,
        });
    }

    fn ring(&mut self, rect: Rect, share: f32) {
        let colors = self.theme.theme.colors;
        let mut arc = |share, color| {
            self.push(Command::Ring {
                rect,
                share,
                width: RING_WIDTH,
                color,
            });
        };
        arc(1.0, colors.control_border.with_opacity(0.45));
        if share > 0.0 {
            arc(share, colors.accent);
        }
    }

    fn slider(&mut self, element: &Element, value: f32) {
        let colors = self.theme.theme.colors;
        let track = slider_track(self.theme, element.rect);
        let radius = track.height / 2.0;
        let unavailable = matches!(element.availability, Availability::Unavailable(_));
        self.fill(track, radius, colors.control_border.with_opacity(0.45));
        let caption = self.line_height(TextRole::Caption);
        let row = element.rect.height - self.status_height(element);
        self.text(
            &element.lines[0],
            track.right() + base::SIZE_SLIDER_KNOB,
            element.rect.y + (row - caption) / 2.0,
            TextRole::Caption,
            colors.text,
        );
        // Senza servizio non c'è una posizione da mostrare.
        if !unavailable {
            let filled = Rect {
                width: track.width * value,
                ..track
            };
            self.push(Command::Fill {
                rect: filled,
                radius,
                paint: Paint::Horizontal(colors.accent, colors.accent_alt),
            });
            let size = base::SIZE_SLIDER_KNOB;
            let knob = Rect::new(
                filled.right() - size / 2.0,
                track.center().y - size / 2.0,
                size,
                size,
            );
            self.glow(knob, size / 2.0, colors.accent_alt);
            self.fill(knob, size / 2.0, colors.accent);
            self.feedback(element, knob, size / 2.0);
            self.fill(knob.inset(3.0), size / 2.0 - 3.0, colors.accent_on);
        }
        self.status(element, element.rect.x, element.rect.y + row);
    }

    fn field(&mut self, element: &Element, empty: bool, icon: Option<&'static str>, invalid: bool) {
        let colors = self.theme.theme.colors;
        let status = self.status_height(element);
        let gap = if status > 0.0 { base::SPACE_1 } else { 0.0 };
        let rect = Rect {
            height: element.rect.height - status - gap,
            ..element.rect
        };
        let opacity = if element.disabled { DISABLED } else { 1.0 };
        let focused = element.id.is_some()
            && element.id == self.interaction.focus()
            && self.interaction.is_active();
        self.fill(rect, base::RADIUS_MD, colors.field.with_opacity(opacity));
        let border = match (invalid, focused) {
            (true, _) => colors.danger,
            (false, true) => colors.link,
            (false, false) => colors.control_border,
        };
        self.stroke(rect, base::RADIUS_MD, border.with_opacity(opacity));

        let size = ICON * icon_factor(self.theme);
        let mut x = rect.x + base::SPACE_3;
        if let Some(name) = icon {
            let area = Rect::new(x, rect.y, size, rect.height);
            let tint = colors.text_secondary.with_opacity(opacity);
            self.icon(name, area.centered(size, size), Some(tint));
        }
        let FieldText { visible, scroll } = field_text(self.theme, element, rect);
        x = visible.x;
        let body = self.line_height(TextRole::Body);
        let y = rect.y + (rect.height - body) / 2.0;
        self.push(Command::PushClip {
            rect: visible,
            radius: 0.0,
        });
        for selected in element.field.selected.iter().filter(|_| focused) {
            let width = selected.end - selected.start;
            let area = Rect::new(x + selected.start - scroll, y, width, body);
            self.fill(area, 0.0, colors.selection);
        }
        let color = if empty {
            colors.text_secondary
        } else {
            colors.text
        };
        self.text(
            &element.lines[0],
            x - scroll,
            y,
            TextRole::Body,
            color.with_opacity(opacity),
        );
        if focused {
            // Sta dopo la lettera scritta per ultima, dalla parte in cui si va avanti.
            let caret = match element.field.rtl_width {
                Some(_) => element.field.caret - CARET,
                None => element.field.caret,
            };
            self.fill(
                Rect::new(x + caret - scroll, y + 1.0, CARET, body - 2.0),
                0.0,
                colors.link,
            );
        }
        self.push(Command::PopClip);
        self.status(element, element.rect.x, rect.bottom() + gap);
    }

    fn status_height(&self, element: &Element) -> f32 {
        element.status.len() as f32 * self.line_height(TextRole::Caption)
    }

    fn status(&mut self, element: &Element, x: f32, top: f32) {
        let colors = self.theme.theme.colors;
        let invalid = matches!(element.kind, Kind::Field { error: Some(_), .. })
            || matches!(element.availability, Availability::Error(_));
        let color = if invalid {
            colors.danger
        } else {
            colors.text_secondary
        };
        let height = self.line_height(TextRole::Caption);
        for (index, line) in element.status.iter().enumerate() {
            self.text(
                line,
                x,
                top + index as f32 * height,
                TextRole::Caption,
                color,
            );
        }
    }
}
