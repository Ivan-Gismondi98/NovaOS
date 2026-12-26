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
    Button,
    Switch,
    Slider,
    TextField,
    NavigationItem,
    ListItem,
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
    /// Motivo di un errore o di una funzione non disponibile.
    pub description: Option<String>,
    pub bounds: Rect,
    pub focused: bool,
    pub disabled: bool,
    pub busy: bool,
    pub invalid: bool,
    pub toggled: Option<Toggled>,
    pub selected: Option<bool>,
}

impl Element {
    pub(crate) fn name(&self) -> &str {
        match &self.kind {
            Kind::Container(_) | Kind::Icon { .. } | Kind::Separator => "",
            Kind::Text { text, .. } => text,
            Kind::Button { label, .. }
            | Kind::Switch { label, .. }
            | Kind::Tile { label, .. }
            | Kind::Slider { label, .. }
            | Kind::Field { label, .. }
            | Kind::NavItem { label, .. }
            | Kind::MenuItem { label, .. }
            | Kind::GridItem { label, .. }
            | Kind::DockItem { label, .. }
            | Kind::Grip { label, .. } => label,
        }
    }

    fn role(&self) -> Option<Role> {
        Some(match &self.kind {
            Kind::Container(_) | Kind::Icon { .. } | Kind::Separator => return None,
            Kind::Text {
                role: TextRole::Heading | TextRole::Title,
                ..
            } => Role::Heading,
            Kind::Text { .. } => Role::Text,
            Kind::Button { .. } => Role::Button,
            Kind::Switch { .. } | Kind::Tile { .. } => Role::Switch,
            Kind::Slider { .. } => Role::Slider,
            Kind::Field { .. } => Role::TextField,
            Kind::NavItem { .. } => Role::NavigationItem,
            Kind::MenuItem { .. } => Role::MenuItem,
            Kind::GridItem { .. } => Role::ListItem,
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
            Kind::Field { edit, .. } => Some(edit.text().into()),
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
            invalid: field_error.is_some() || matches!(self.availability, Availability::Error(_)),
            description: field_error.or_else(|| match &self.availability {
                Availability::Error(reason) | Availability::Unavailable(reason) => {
                    Some(reason.clone())
                }
                Availability::Ready | Availability::Busy => None,
            }),
            bounds: self.rect,
            focused: self.id.is_some() && self.id == interaction.focus(),
            disabled: self.disabled || unavailable,
            busy: self.availability == Availability::Busy,
            toggled,
            selected: match self.kind {
                Kind::NavItem { selected, .. }
                | Kind::GridItem { selected, .. }
                | Kind::Grip { selected, .. } => Some(selected),
                _ => None,
            },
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
                description: None,
                bounds: layer.rect,
                focused: false,
                disabled: !self.is_reachable(index),
                busy: false,
                invalid: false,
                toggled: None,
                selected: None,
            });
            nodes.extend(
                self.elements
                    .iter()
                    .filter(|element| element.layer == index)
                    .filter_map(|element| {
                        Some(element.semantics(element.role()?, parent, interaction))
                    }),
            );
        }
        nodes
    }
}
