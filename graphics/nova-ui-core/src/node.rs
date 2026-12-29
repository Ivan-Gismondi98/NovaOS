use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use nova_theme::{Color, Theme};

use crate::{Bitmap, Cell, Grid, Rect, TextEdit};

/// Passo di un cursore senza valori fissi.
const SLIDER_STEP: f32 = 0.05;

/// Identifica un componente fra un frame e l'altro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WidgetId {
    name: &'static str,
    item: u32,
}

impl WidgetId {
    pub const fn new(name: &'static str) -> Self {
        Self { name, item: 0 }
    }

    /// Identificatore per la riga `item` di un elenco.
    pub const fn item(self, item: u32) -> Self {
        Self { item, ..self }
    }
}

/// Stato del servizio dietro a un controllo.
///
/// I motivi sono testi per l'utente: un controllo non disponibile li mostra al posto di un
/// valore inventato.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Availability {
    #[default]
    Ready,
    Busy,
    Error(String),
    Unavailable(String),
}

impl Availability {
    pub fn accepts_input(&self) -> bool {
        matches!(self, Self::Ready | Self::Error(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    /// Quanto serve al contenuto.
    Content,
    /// Divide in parti uguali lo spazio rimasto.
    Fill,
    Fixed(f32),
}

/// Allineamento dei figli sull'asse secondario.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    Stretch,
}

/// Superficie disegnata dietro a un contenitore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    None,
    Window,
    Panel,
    Bar,
    Dock,
    Card,
    /// Fasce di una finestra, a filo dei suoi bordi.
    TitleBar,
    Sidebar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRole {
    Caption,
    Body,
    Label,
    Heading,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    /// Senza fondo finché il puntatore non passa sopra.
    Plain,
}

/// Parte di un'icona che resta ferma mentre cresce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomFrom {
    Center,
    /// Il centro del lato inferiore.
    Bottom,
}

/// Ingrandimento di un elemento del dock: cambia il disegno, non la disposizione.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// 1 a riposo.
    pub factor: f32,
    /// Il valore più alto di `factor`. L'icona si prepara una volta sola, per questo.
    pub largest: f32,
    pub from: ZoomFrom,
    /// Punti attorno all'icona a riposo che si possono premere.
    pub reach: f32,
}

impl Zoom {
    pub(crate) fn applied(self, rest: Rect) -> Rect {
        let side = rest.width * self.factor;
        let center = rest.center();
        let y = match self.from {
            ZoomFrom::Center => center.y - side / 2.0,
            ZoomFrom::Bottom => rest.bottom() - side,
        };
        Rect::new(center.x - side / 2.0, y, side, side)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Row,
    Column,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Container(Direction),
    Text {
        text: String,
        role: TextRole,
        secondary: bool,
        wrap: bool,
    },
    Icon {
        icon: &'static str,
        size: f32,
        colored: bool,
    },
    /// Quanto di qualcosa è trascorso, da 0 a 1.
    Ring {
        share: f32,
        size: f32,
    },
    Image {
        bitmap: Bitmap,
        label: String,
        /// Dimensioni massime. L'immagine conserva le proporzioni e non viene ingrandita.
        limit: (f32, f32),
    },
    Grid {
        label: String,
        /// Riga in uso, per chi non la vede.
        line: String,
        grid: Arc<Grid>,
        cell: Cell,
    },
    Page {
        label: String,
        picture: Option<Bitmap>,
        /// Pixel dell'immagine per ogni punto.
        scale: f32,
    },
    Button {
        label: String,
        icon: Option<&'static str>,
        icon_only: bool,
        style: ButtonStyle,
    },
    Switch {
        label: String,
        on: bool,
    },
    Radio {
        label: String,
        /// Colore di cui mostra un campione.
        sample: Option<Color>,
        selected: bool,
    },
    Tile {
        label: String,
        icon: &'static str,
        on: bool,
    },
    Slider {
        label: String,
        value: f32,
        /// Quanto si muove con un tasto.
        step: f32,
        value_text: Option<String>,
    },
    Field {
        label: String,
        placeholder: String,
        edit: TextEdit,
        icon: Option<&'static str>,
        error: Option<String>,
        /// Per chi usa un lettore dello schermo.
        hint: Option<String>,
    },
    NavItem {
        label: String,
        icon: &'static str,
        selected: bool,
    },
    MenuItem {
        label: String,
        shortcut: Option<String>,
    },
    Preview {
        label: String,
        height: f32,
        selected: bool,
    },
    GridItem {
        label: String,
        icon: &'static str,
        size: f32,
        /// Come in [`Self::DockItem`].
        initial: Option<String>,
        selected: bool,
    },
    /// Riga di un elenco di applicazioni, con una descrizione sotto al nome.
    ListItem {
        label: String,
        detail: String,
        icon: &'static str,
        initial: Option<String>,
        /// Al posto dell'icona.
        picture: Option<Bitmap>,
        /// L'icona è un simbolo, con il colore del testo.
        is_symbol: bool,
        /// Assente se le righe si usano e basta, senza sceglierle.
        selected: Option<bool>,
    },
    DockItem {
        label: String,
        icon: &'static str,
        /// Lato dell'icona.
        size: f32,
        /// Scritta sull'icona, se è generica.
        initial: Option<String>,
        running: bool,
        zoom: Option<Zoom>,
        /// Finestra ridotta a icona: l'icona dell'applicazione sta nell'angolo di un riquadro.
        is_window: bool,
    },
    Grip {
        label: String,
        selected: bool,
    },
    Separator,
    /// Il figlio può essere più alto della zona che lo mostra.
    Scroll {
        label: String,
        offset: f32,
    },
}

/// Descrizione di un componente e dei suoi figli, ricreata a ogni frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub(crate) id: Option<WidgetId>,
    pub(crate) kind: Kind,
    pub(crate) width: Length,
    pub(crate) height: Length,
    pub(crate) padding: f32,
    pub(crate) gap: f32,
    pub(crate) align: Align,
    pub(crate) surface: Surface,
    pub(crate) disabled: bool,
    pub(crate) availability: Availability,
    pub(crate) children: Vec<Self>,
}

impl Node {
    fn with_kind(id: Option<WidgetId>, kind: Kind) -> Self {
        Self {
            id,
            kind,
            width: Length::Content,
            height: Length::Content,
            padding: 0.0,
            gap: 0.0,
            align: Align::Start,
            surface: Surface::None,
            disabled: false,
            availability: Availability::Ready,
            children: Vec::new(),
        }
    }

    pub fn row(children: impl Into<Vec<Self>>) -> Self {
        let mut node = Self::with_kind(None, Kind::Container(Direction::Row));
        node.children = children.into();
        node.align = Align::Center;
        node
    }

    pub fn column(children: impl Into<Vec<Self>>) -> Self {
        let mut node = Self::with_kind(None, Kind::Container(Direction::Column));
        node.children = children.into();
        node.align = Align::Stretch;
        node
    }

    /// Spazio elastico.
    pub fn spacer() -> Self {
        Self::row([]).width(Length::Fill).height(Length::Fill)
    }

    pub fn separator() -> Self {
        Self::with_kind(None, Kind::Separator)
    }

    /// Zona che scorre in verticale, alta quanto lo spazio disponibile. `offset` è la parte nascosta in alto:
    /// la cambia [`crate::Action::Scroll`].
    pub fn scroll(id: WidgetId, label: impl Into<String>, offset: f32, child: Self) -> Self {
        let mut node = Self::with_kind(
            Some(id),
            Kind::Scroll {
                label: label.into(),
                offset,
            },
        );
        node.children = [child].into();
        node.width(Length::Fill).height(Length::Fill)
    }

    /// Riga singola, accorciata con i puntini se non entra.
    pub fn text(text: impl Into<String>, role: TextRole) -> Self {
        Self::with_kind(
            None,
            Kind::Text {
                text: text.into(),
                role,
                secondary: false,
                wrap: false,
            },
        )
    }

    /// Testo su più righe, largo quanto lo spazio disponibile.
    pub fn paragraph(text: impl Into<String>, role: TextRole) -> Self {
        let mut node = Self::text(text, role).width(Length::Fill);
        if let Kind::Text { wrap, .. } = &mut node.kind {
            *wrap = true;
        }
        node
    }

    /// Icona decorativa: le tecnologie assistive la ignorano.
    pub fn icon(icon: &'static str, size: f32) -> Self {
        Self::with_kind(
            None,
            Kind::Icon {
                icon,
                size,
                colored: false,
            },
        )
    }

    /// Come [`Node::icon`], per i disegni che hanno colori propri.
    pub fn picture(icon: &'static str, size: f32) -> Self {
        Self::with_kind(
            None,
            Kind::Icon {
                icon,
                size,
                colored: true,
            },
        )
    }

    /// Anello che si riempie in senso orario, dall'alto. Chi non lo vede deve trovare altrove ciò che significa.
    pub fn ring(share: f32, size: f32) -> Self {
        Self::with_kind(None, Kind::Ring { share, size })
    }

    /// Immagine dell'applicazione, ridotta quanto serve per stare in `limit`. `label` dice che cosa mostra a chi non
    /// la vede.
    pub fn image(bitmap: Bitmap, label: impl Into<String>, limit: (f32, f32)) -> Self {
        Self::with_kind(
            None,
            Kind::Image {
                bitmap,
                label: label.into(),
                limit,
            },
        )
    }

    /// Un'immagine con cui si può interagire: riceve il focus, si trascina con il mouse e sente la rotellina.
    #[must_use]
    pub fn interactive(mut self, id: WidgetId) -> Self {
        if matches!(self.kind, Kind::Image { .. }) {
            self.id = Some(id);
        }
        self
    }

    /// Griglia di caratteri che riempie lo spazio disponibile. Riceve ogni tasto, anche quelli che altrove spostano il
    /// focus. `line` è il testo della riga in uso.
    pub fn grid(
        id: WidgetId,
        label: impl Into<String>,
        line: impl Into<String>,
        grid: Arc<Grid>,
        cell: Cell,
    ) -> Self {
        let kind = Kind::Grid {
            label: label.into(),
            line: line.into(),
            grid,
            cell,
        };
        Self::with_kind(Some(id), kind)
            .width(Length::Fill)
            .height(Length::Fill)
    }

    /// Contenuto disegnato da altri, per esempio una pagina web, che riempie lo spazio disponibile. Riceve puntatore, tasti
    /// e testo come la griglia. L'immagine parte dall'angolo in alto a sinistra, con un pixel per ogni pixel dello schermo
    /// se `scale` è quella della finestra. Una schermata ne contiene al massimo una.
    pub fn page(
        id: WidgetId,
        label: impl Into<String>,
        picture: Option<Bitmap>,
        scale: f32,
    ) -> Self {
        let kind = Kind::Page {
            label: label.into(),
            picture,
            scale,
        };
        Self::with_kind(Some(id), kind)
            .width(Length::Fill)
            .height(Length::Fill)
    }

    pub fn button(id: WidgetId, label: impl Into<String>, style: ButtonStyle) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Button {
                label: label.into(),
                icon: None,
                icon_only: false,
                style,
            },
        )
    }

    /// Pulsante con la sola icona; `name` serve alle tecnologie assistive.
    pub fn icon_button(id: WidgetId, icon: &'static str, name: impl Into<String>) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Button {
                label: name.into(),
                icon: Some(icon),
                icon_only: true,
                style: ButtonStyle::Plain,
            },
        )
    }

    pub fn switch(id: WidgetId, label: impl Into<String>, on: bool) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Switch {
                label: label.into(),
                on,
            },
        )
        .width(Length::Fill)
    }

    /// Una scelta tra più possibili, che si escludono a vicenda. Le altre sono i suoi fratelli.
    pub fn radio(id: WidgetId, label: impl Into<String>, selected: bool) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Radio {
                label: label.into(),
                sample: None,
                selected,
            },
        )
        .width(Length::Fill)
    }

    /// Mostra un campione del colore da scegliere.
    pub fn sample(mut self, color: Color) -> Self {
        if let Kind::Radio { sample, .. } = &mut self.kind {
            *sample = Some(color);
        }
        self
    }

    /// Interruttore dei Controlli Rapidi, disegnato secondo il tema.
    pub fn tile(id: WidgetId, icon: &'static str, label: impl Into<String>, on: bool) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Tile {
                label: label.into(),
                icon,
                on,
            },
        )
        .width(Length::Fill)
    }

    /// Cursore; `value` va da 0 a 1.
    pub fn slider(id: WidgetId, label: impl Into<String>, value: f32) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Slider {
                label: label.into(),
                value: value.clamp(0.0, 1.0),
                step: SLIDER_STEP,
                value_text: None,
            },
        )
        .width(Length::Fill)
    }

    pub fn field(
        id: WidgetId,
        label: impl Into<String>,
        placeholder: impl Into<String>,
        edit: &TextEdit,
    ) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Field {
                label: label.into(),
                placeholder: placeholder.into(),
                edit: edit.without_history(),
                icon: None,
                error: None,
                hint: None,
            },
        )
        .width(Length::Fill)
    }

    pub fn nav_item(
        id: WidgetId,
        icon: &'static str,
        label: impl Into<String>,
        selected: bool,
    ) -> Self {
        Self::with_kind(
            Some(id),
            Kind::NavItem {
                label: label.into(),
                icon,
                selected,
            },
        )
        .width(Length::Fill)
    }

    pub fn menu_item(id: WidgetId, label: impl Into<String>, shortcut: Option<&str>) -> Self {
        Self::with_kind(
            Some(id),
            Kind::MenuItem {
                label: label.into(),
                shortcut: shortcut.map(Into::into),
            },
        )
        .width(Length::Fill)
    }

    /// Icona grande con il nome sotto, per griglie di file e applicazioni.
    pub fn grid_item(
        id: WidgetId,
        icon: &'static str,
        size: f32,
        label: impl Into<String>,
        selected: bool,
    ) -> Self {
        Self::with_kind(
            Some(id),
            Kind::GridItem {
                label: label.into(),
                icon,
                size,
                initial: None,
                selected,
            },
        )
        .width(Length::Fill)
    }

    /// Riquadro per un'immagine alta `height`, con il nome sotto. Chi lo usa la disegna in [`crate::preview_area`].
    pub fn preview(id: WidgetId, label: impl Into<String>, height: f32, selected: bool) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Preview {
                label: label.into(),
                height,
                selected,
            },
        )
        .width(Length::Fill)
    }

    /// Riga di un elenco: icona, nome e, se non è vuota, una descrizione su una riga.
    pub fn list_item(
        id: WidgetId,
        icon: &'static str,
        label: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self::with_kind(
            Some(id),
            Kind::ListItem {
                label: label.into(),
                detail: detail.into(),
                icon,
                initial: None,
                picture: None,
                is_symbol: false,
                selected: None,
            },
        )
        .width(Length::Fill)
    }

    /// L'icona di una riga è uno dei simboli del sistema, e non quella a colori di un'applicazione o di un luogo.
    #[must_use]
    pub fn symbol(mut self) -> Self {
        if let Kind::ListItem { is_symbol, .. } = &mut self.kind {
            *is_symbol = true;
        }
        self
    }

    /// Un'immagine al posto dell'icona di una riga. Mantiene le proporzioni.
    #[must_use]
    pub fn with_picture(mut self, bitmap: Bitmap) -> Self {
        if let Kind::ListItem { picture, .. } = &mut self.kind {
            *picture = Some(bitmap);
        }
        self
    }

    pub fn dock_item(
        id: WidgetId,
        icon: &'static str,
        size: f32,
        label: impl Into<String>,
        running: bool,
    ) -> Self {
        Self::with_kind(
            Some(id),
            Kind::DockItem {
                label: label.into(),
                icon,
                size,
                initial: None,
                running,
                zoom: None,
                is_window: false,
            },
        )
    }

    /// Finestra ridotta a icona in un dock: un riquadro con l'icona dell'applicazione, di lato `size`, nell'angolo. Chi
    /// lo usa disegna la finestra in [`crate::dock_window_area`].
    pub fn dock_window(
        id: WidgetId,
        icon: &'static str,
        size: f32,
        label: impl Into<String>,
        (width, height): (f32, f32),
    ) -> Self {
        let mut node = Self::dock_item(id, icon, size, label, false)
            .width(Length::Fixed(width))
            .height(Length::Fixed(height));
        if let Kind::DockItem { is_window, .. } = &mut node.kind {
            *is_window = true;
        }
        node
    }

    /// Elemento di un dock che ingrandisce ciò che sta vicino al puntatore. La crescita prende il posto dello sfondo che
    /// indica il componente.
    pub fn zoomed(mut self, value: Zoom) -> Self {
        if let Kind::DockItem { zoom, .. } = &mut self.kind {
            *zoom = Some(value);
        }
        self
    }

    /// Copre un componente mentre lo si modifica e mostra i punti di ridimensionamento.
    pub fn grip(id: WidgetId, label: impl Into<String>, selected: bool) -> Self {
        Self::with_kind(
            Some(id),
            Kind::Grip {
                label: label.into(),
                selected,
            },
        )
        .width(Length::Fill)
        .height(Length::Fill)
    }

    pub fn width(mut self, width: Length) -> Self {
        self.width = width;
        self
    }

    pub fn height(mut self, height: Length) -> Self {
        self.height = height;
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn surface(mut self, surface: Surface) -> Self {
        self.surface = surface;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Mostra il componente e i suoi figli senza poterli usare, per esempio in un'anteprima.
    #[must_use]
    pub fn inert(mut self) -> Self {
        self.disabled = true;
        self.children = self.children.into_iter().map(Self::inert).collect();
        self
    }

    pub fn availability(mut self, availability: Availability) -> Self {
        self.availability = availability;
        self
    }

    /// Usa il colore secondario; vale solo per i testi.
    pub fn secondary(mut self) -> Self {
        if let Kind::Text { secondary, .. } = &mut self.kind {
            *secondary = true;
        }
        self
    }

    /// Icona a sinistra; vale per pulsanti e campi.
    pub fn leading_icon(mut self, name: &'static str) -> Self {
        if let Kind::Button { icon, .. } | Kind::Field { icon, .. } = &mut self.kind {
            *icon = Some(name);
        }
        self
    }

    /// Valore di un cursore nella sua unità, al posto della percentuale della corsa.
    pub fn value_text(mut self, text: impl Into<String>) -> Self {
        if let Kind::Slider { value_text, .. } = &mut self.kind {
            *value_text = Some(text.into());
        }
        self
    }

    /// Numero di passi di un cursore: un tasto ne percorre sempre uno intero.
    pub fn steps(mut self, count: u16) -> Self {
        if let Kind::Slider { step, .. } = &mut self.kind {
            *step = 1.0 / f32::from(count.max(1));
        }
        self
    }

    /// Distingue tra loro le applicazioni che hanno la stessa icona, con la prima lettera del nome.
    pub fn with_initial(self) -> Self {
        let name = match &self.kind {
            Kind::DockItem { label, .. }
            | Kind::GridItem { label, .. }
            | Kind::ListItem { label, .. } => label.clone(),
            _ => return self,
        };
        self.with_initial_of(&name)
    }

    /// Come [`Self::with_initial`], con l'iniziale di un altro nome: una finestra non si chiama come la sua applicazione.
    pub fn with_initial_of(mut self, name: &str) -> Self {
        if let Kind::DockItem { initial, .. }
        | Kind::GridItem { initial, .. }
        | Kind::ListItem { initial, .. } = &mut self.kind
        {
            let first = name.chars().find(|character| character.is_alphanumeric());
            *initial = first.map(|first| first.to_uppercase().collect());
        }
        self
    }

    /// Riga di un elenco in cui si sceglie prima di agire.
    pub fn selected(mut self, is_selected: bool) -> Self {
        if let Kind::ListItem { selected, .. } = &mut self.kind {
            *selected = Some(is_selected);
        }
        self
    }

    /// Aspetto di un pulsante, per esempio per indicare che la sua scelta è attiva.
    pub fn style(mut self, new: ButtonStyle) -> Self {
        if let Kind::Button { style, .. } = &mut self.kind {
            *style = new;
        }
        self
    }

    /// Ciò che un lettore dello schermo aggiunge, e ripete quando cambia: per esempio che cosa apre Invio.
    #[must_use]
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        if let Kind::Field { hint, .. } = &mut self.kind {
            *hint = Some(text.into());
        }
        self
    }

    /// Messaggio di errore sotto al campo.
    pub fn error(mut self, message: Option<String>) -> Self {
        if let Kind::Field { error, .. } = &mut self.kind {
            *error = message;
        }
        self
    }
}

/// Un livello modale riceve tutto l'input e trattiene il focus finché è aperto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Modality {
    #[default]
    None,
    /// Si chiude solo con una scelta esplicita o con Esc.
    Dialog,
    /// Menu: si chiude anche premendo fuori.
    Popup,
    /// Modifica della disposizione: i livelli di questo tipo ricevono l'input insieme.
    Edit,
}

/// Colori ammessi per una superficie: su ciascuno la leggibilità del testo è verificata.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayerColor {
    #[default]
    Panel,
    Window,
    TitleBar,
}

impl LayerColor {
    /// Opacità sotto alla quale il contrasto non è garantito: `nova-theme` la verifica.
    pub fn minimum_opacity(self, theme: &Theme) -> f32 {
        match self {
            Self::Panel | Self::Window => theme.materials.panel,
            Self::TitleBar => theme.materials.window.max(theme.materials.panel),
        }
    }
}

/// Aspetto scelto dall'utente per un livello. `None` segue il tema.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayerStyle {
    pub radius: Option<f32>,
    /// Non scende sotto quella del tema, che garantisce il contrasto.
    pub opacity: Option<f32>,
    pub color: Option<LayerColor>,
}

/// Spazio fra un componente e il contorno che lo evidenzia.
const GRIP_MARGIN: f32 = 8.0;

/// Finestra, pannello o menu collocato sullo schermo. L'ultimo livello sta sopra gli altri.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: WidgetId,
    pub name: String,
    pub rect: Rect,
    pub root: Node,
    pub modality: Modality,
    /// Finestra attiva; quelle inattive hanno il titolo attenuato e un'ombra più leggera.
    pub active: bool,
    pub style: LayerStyle,
    pub place: Placement,
}

/// Posizione di un livello.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Placement {
    /// Quella di [`Layer::rect`].
    #[default]
    Fixed,
    /// Attorno a un livello già presente, con questo margine.
    Cover(WidgetId, f32),
    /// Sotto a un componente già presente, o sopra se manca lo spazio, senza uscire dal primo livello.
    Below(WidgetId),
    /// Al centro del primo livello.
    Center,
}

impl Layer {
    /// Un'altezza pari a zero in `rect` adatta il livello al contenuto.
    pub fn new(id: WidgetId, name: impl Into<String>, rect: Rect, root: Node) -> Self {
        Self {
            id,
            name: name.into(),
            rect,
            root,
            modality: Modality::None,
            active: true,
            style: LayerStyle::default(),
            place: Placement::Fixed,
        }
    }

    pub fn modality(mut self, modality: Modality) -> Self {
        self.modality = modality;
        self
    }

    /// Copre un livello già presente, qualunque sia la sua altezza.
    pub fn covering(id: WidgetId, name: impl Into<String>, target: WidgetId, root: Node) -> Self {
        let mut layer = Self::new(id, name, Rect::default(), root);
        layer.place = Placement::Cover(target, GRIP_MARGIN);
        layer
    }

    /// Menu aperto da un componente, largo `width` e alto quanto il contenuto.
    pub fn menu(
        id: WidgetId,
        name: impl Into<String>,
        opener: WidgetId,
        width: f32,
        root: Node,
    ) -> Self {
        let mut layer = Self::new(id, name, Rect::new(0.0, 0.0, width, 0.0), root);
        layer.place = Placement::Below(opener);
        layer.modality(Modality::Popup)
    }

    /// Domanda al centro della finestra, larga `width` e alta quanto il contenuto.
    pub fn dialog(id: WidgetId, name: impl Into<String>, width: f32, root: Node) -> Self {
        let mut layer = Self::new(id, name, Rect::new(0.0, 0.0, width, 0.0), root);
        layer.place = Placement::Center;
        layer.modality(Modality::Dialog)
    }

    pub fn inactive(mut self) -> Self {
        self.active = false;
        self
    }
}
