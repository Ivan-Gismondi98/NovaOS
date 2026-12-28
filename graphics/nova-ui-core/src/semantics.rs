use alloc::string::String;
use alloc::vec::Vec;

use crate::frame::{Element, slider_value};
use crate::node::Kind;
use crate::{Availability, Frame, Interaction, Modality, Rect, TextRole, WidgetId};

/// Ruolo comunicato alle tecnologie assistive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Window,
    Dialog,
    Menu,
    Heading,
    Text,
    Image,
    Button,
    Switch,
    /// Una scelta tra più possibili.
    Radio,
    Slider,
    TextField,
    NavigationItem,
    List,
    ListItem,
    Terminal,
    /// Contenuto disegnato da altri, come una pagina web.
    Page,
    MenuItem,
    DockItem,
    /// Parte della Desktop Shell che si può spostare e ridimensionare.
    Component,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggled {
    On,
    Off,
}

/// Nodo dell'albero semantico. È un modello neutro: il collegamento a un lettore di schermo
/// richiede il servizio di accessibilità, non ancora presente.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticNode {
    pub id: Option<WidgetId>,
    /// Indice del nodo che lo contiene.
    pub parent: Option<usize>,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    /// Parte selezionata di un campo di testo. Mai di una password.
    pub selection: Option<String>,
    /// Motivo di un errore o di una funzione non disponibile.
    pub description: Option<String>,
    pub bounds: Rect,
    pub focused: bool,
    pub disabled: bool,
    pub busy: bool,
    pub invalid: bool,
    pub toggled: Option<Toggled>,
    pub selected: Option<bool>,
    /// Posto nell'elenco, nel menu o nel dock.
    pub position: Option<Position>,
    /// Una password: il valore sono solo i segni che la nascondono.
    pub is_protected: bool,
}

/// "3 di 12".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// Il primo è 1.
    pub index: usize,
    pub count: usize,
}

impl Element {
    pub(crate) fn name(&self) -> &str {
        match &self.kind {
            Kind::Container(_) | Kind::Icon { .. } | Kind::Ring { .. } | Kind::Separator => "",
            Kind::Text { text, .. } => text,
            Kind::Image { label, .. }
            | Kind::Grid { label, .. }
            | Kind::Page { label, .. }
            | Kind::Scroll { label, .. }
            | Kind::Button { label, .. }
            | Kind::Switch { label, .. }
            | Kind::Radio { label, .. }
            | Kind::Tile { label, .. }
            | Kind::Slider { label, .. }
            | Kind::Field { label, .. }
            | Kind::NavItem { label, .. }
            | Kind::MenuItem { label, .. }
            | Kind::GridItem { label, .. }
            | Kind::Preview { label, .. }
            | Kind::ListItem { label, .. }
            | Kind::DockItem { label, .. }
            | Kind::Grip { label, .. } => label,
        }
    }

    fn role(&self) -> Option<Role> {
        Some(match &self.kind {
            Kind::Container(_) | Kind::Icon { .. } | Kind::Ring { .. } | Kind::Separator => {
                return None;
            }
            Kind::Text {
                role: TextRole::Heading | TextRole::Title,
                ..
            } => Role::Heading,
            Kind::Text { .. } => Role::Text,
            Kind::Image { .. } => Role::Image,
            Kind::Grid { .. } => Role::Terminal,
            Kind::Page { .. } => Role::Page,
            Kind::Button { .. } => Role::Button,
            Kind::Switch { .. } | Kind::Tile { .. } => Role::Switch,
            Kind::Radio { .. } => Role::Radio,
            Kind::Slider { .. } => Role::Slider,
            Kind::Field { .. } => Role::TextField,
            Kind::NavItem { .. } => Role::NavigationItem,
            Kind::MenuItem { .. } => Role::MenuItem,
            Kind::Scroll { .. } => Role::List,
            Kind::GridItem { .. } | Kind::Preview { .. } | Kind::ListItem { .. } => Role::ListItem,
            Kind::DockItem { .. } => Role::DockItem,
            Kind::Grip { .. } => Role::Component,
        })
    }

    fn semantics(&self, role: Role, parent: usize, interaction: &Interaction) -> SemanticNode {
        let unavailable = matches!(self.availability, Availability::Unavailable(_));
        let field_error = match &self.kind {
            Kind::Field { error, .. } => error.clone(),
            _ => None,
        };
        let value = match &self.kind {
            // Senza servizio non esiste un valore da leggere.
            _ if unavailable => None,
            Kind::Slider {
                value, value_text, ..
            } => Some(slider_value(*value, value_text.as_deref())),
            Kind::Field { edit, .. } => Some(edit.shown()),
            Kind::Grid { line, .. } => Some(line.clone()),
            // La scritta a destra: una scorciatoia, o lo stato.
            Kind::MenuItem { shortcut, .. } => shortcut.clone(),
            Kind::ListItem { detail, .. } if !detail.is_empty() => Some(detail.clone()),
            Kind::DockItem { running: true, .. } => Some("In esecuzione".into()),
            _ => None,
        };
        let toggled = match self.kind {
            Kind::Switch { on, .. } | Kind::Tile { on, .. } if !unavailable => {
                Some(if on { Toggled::On } else { Toggled::Off })
            }
            _ => None,
        };
        SemanticNode {
            id: self.id,
            parent: Some(parent),
            role,
            name: self.name().into(),
            value,
            selection: match &self.kind {
                Kind::Field { edit, .. } if !edit.is_secret() && !edit.selected().is_empty() => {
                    Some(edit.selected().into())
                }
                _ => None,
            },
            invalid: field_error.is_some() || matches!(self.availability, Availability::Error(_)),
            description: field_error.or_else(|| match &self.availability {
                Availability::Error(reason) | Availability::Unavailable(reason) => {
                    Some(reason.clone())
                }
                Availability::Ready | Availability::Busy => match &self.kind {
                    Kind::Field { hint, .. } => hint.clone(),
                    _ => None,
                },
            }),
            bounds: self.rect,
            focused: self.id.is_some() && self.id == interaction.focus(),
            disabled: self.disabled || unavailable,
            busy: self.availability == Availability::Busy,
            toggled,
            selected: match self.kind {
                Kind::NavItem { selected, .. }
                | Kind::Radio { selected, .. }
                | Kind::GridItem { selected, .. }
                | Kind::Preview { selected, .. }
                | Kind::Grip { selected, .. } => Some(selected),
                Kind::ListItem { selected, .. } => selected,
                _ => None,
            },
            position: None,
            is_protected: matches!(&self.kind, Kind::Field { edit, .. } if edit.is_secret()),
        }
    }
}

impl Frame {
    /// Albero semantico della schermata: un nodo per livello, seguito dai suoi componenti.
    pub fn semantics(&self, interaction: &Interaction) -> Vec<SemanticNode> {
        let mut nodes = Vec::new();
        for (index, layer) in self.layers.iter().enumerate() {
            let parent = nodes.len();
            nodes.push(SemanticNode {
                id: Some(layer.id),
                parent: None,
                role: match layer.modality {
                    Modality::None => Role::Window,
                    Modality::Dialog | Modality::Edit => Role::Dialog,
                    Modality::Popup => Role::Menu,
                },
                name: layer.name.clone(),
                value: None,
                selection: None,
                description: None,
                bounds: layer.rect,
                focused: false,
                disabled: !self.is_reachable(index),
                busy: false,
                invalid: false,
                toggled: None,
                selected: None,
                position: None,
                is_protected: false,
            });
            // Elenchi già incontrati: indice del componente e del suo nodo.
            let mut lists = Vec::new();
            for (at, element) in self.elements.iter().enumerate() {
                let Some(role) = element.role().filter(|_| element.layer == index) else {
                    continue;
                };
                let list = self.list_of(element);
                let parent = lists
                    .iter()
                    .find(|(list_at, _)| Some(*list_at) == list)
                    .map_or(parent, |(_, node)| *node);
                if role == Role::List {
                    lists.push((at, nodes.len()));
                }
                let mut node = element.semantics(role, parent, interaction);
                node.position = self.position(at, element);
                nodes.push(node);
            }
        }
        nodes
    }

    /// Zona scorrevole più vicina che contiene il componente.
    fn list_of(&self, element: &Element) -> Option<usize> {
        let mut parent = element.parent;
        while let Some(index) = parent {
            let element = self.elements.get(index)?;
            if matches!(element.kind, Kind::Scroll { .. }) {
                return Some(index);
            }
            parent = element.parent;
        }
        None
    }

    fn position(&self, at: usize, element: &Element) -> Option<Position> {
        if !matches!(
            element.kind,
            Kind::NavItem { .. }
                | Kind::MenuItem { .. }
                | Kind::GridItem { .. }
                | Kind::Preview { .. }
                | Kind::ListItem { .. }
                | Kind::Radio { .. }
                | Kind::DockItem { .. }
        ) {
            return None;
        }
        let siblings = |elements: &[Element]| {
            let is_sibling = |other: &&Element| element.is_sibling(other);
            elements.iter().filter(is_sibling).count()
        };
        Some(Position {
            index: siblings(self.elements.get(..=at)?),
            count: siblings(&self.elements),
        })
    }
}
