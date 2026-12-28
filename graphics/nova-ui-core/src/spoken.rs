//! Ciò che un lettore dello schermo dice: il componente in uso quando cambia, poi solo ciò che cambia in lui.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{Role, SemanticNode, Toggled, WidgetId};

impl Role {
    /// Vuoto se il nome basta.
    fn spoken(self) -> &'static str {
        match self {
            Self::Window | Self::Text | Self::ListItem => "",
            Self::Dialog => "finestra di dialogo",
            Self::Menu => "menu",
            Self::MenuItem => "voce di menu",
            Self::Heading => "titolo",
            Self::Image => "immagine",
            Self::Terminal => "terminale",
            Self::Page => "pagina",
            Self::Button => "pulsante",
            Self::Switch => "interruttore",
            Self::Radio => "scelta",
            Self::Slider => "cursore",
            Self::TextField => "campo di testo",
            Self::NavigationItem => "pagina",
            Self::List => "elenco",
            Self::DockItem => "dock",
            Self::Component => "componente da spostare",
        }
    }
}

/// Unisce le parti che non sono vuote.
fn join(parts: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join(", ")
}

impl SemanticNode {
    /// "Contrasto aumentato, interruttore, acceso". Una password è solo un campo protetto.
    pub fn spoken(&self) -> String {
        let role = if self.is_protected {
            "campo protetto"
        } else {
            self.role.spoken()
        };
        let place = self.position.filter(|place| place.count > 1);
        join([
            self.name.clone(),
            role.into(),
            self.state(),
            self.spoken_value(),
            place.map_or_else(String::new, |place| {
                format!("{} di {}", place.index, place.count)
            }),
            self.description.clone().unwrap_or_default(),
        ])
    }

    fn spoken_value(&self) -> String {
        if self.is_protected {
            return String::new();
        }
        self.value.clone().unwrap_or_default()
    }

    fn state(&self) -> String {
        let toggled = match (self.role, self.toggled) {
            (_, None) => "",
            (_, Some(Toggled::On)) => "acceso",
            (_, Some(Toggled::Off)) => "spento",
        };
        let is = |condition: bool, text: &str| {
            if condition {
                text.into()
            } else {
                String::new()
            }
        };
        join([
            toggled.into(),
            is(self.selected == Some(true), "selezionato"),
            is(self.disabled, "non disponibile"),
            is(self.busy, "occupato"),
            is(self.invalid, "da correggere"),
        ])
    }

    /// Ciò che è cambiato nello stesso componente.
    fn spoken_change(&self, before: &Self) -> String {
        let (value, old) = (self.value.as_deref(), before.value.as_deref());
        let is_changed = value != old;
        let value = match (self.role, value, old) {
            _ if !is_changed => String::new(),
            _ if self.is_protected => "un carattere".into(),
            // Chi scrive sente il carattere, non ogni volta tutto il testo.
            (Role::TextField | Role::Terminal, Some(value), Some(old)) => typed(value, old),
            _ => self.spoken_value(),
        };
        let selection = match &self.selection {
            _ if self.selection == before.selection => String::new(),
            Some(text) => format!("«{text}» selezionato"),
            // Chi cancella o sostituisce sente già che cosa cambia.
            None if is_changed => String::new(),
            None => "niente di selezionato".into(),
        };
        let state = if self.state() == before.state() {
            String::new()
        } else if self.state().is_empty() {
            "non selezionato".into()
        } else {
            self.state()
        };
        let name = if self.name == before.name {
            String::new()
        } else {
            self.name.clone()
        };
        let description = if self.description == before.description {
            None
        } else {
            self.description.clone()
        };
        join([
            name,
            state,
            value,
            selection,
            description.unwrap_or_default(),
        ])
    }
}

/// Un solo carattere aggiunto o tolto alla fine, altrimenti tutto il testo.
fn typed(value: &str, old: &str) -> String {
    let single = |text: &str| {
        let mut characters = text.chars();
        let character = characters.next()?;
        if characters.next().is_some() {
            return None;
        }
        Some(if character == ' ' {
            "spazio".to_string()
        } else {
            character.to_string()
        })
    };
    if let Some(added) = value.strip_prefix(old).and_then(single) {
        return added;
    }
    if let Some(removed) = old.strip_prefix(value).and_then(single) {
        return format!("{removed} cancellato");
    }
    if value.is_empty() {
        "vuoto".into()
    } else {
        value.into()
    }
}

/// Byte che il servizio grafico accetta per una descrizione.
const LENGTH: usize = 750;

/// Segue una schermata per conto di un lettore.
#[derive(Clone, Debug, Default)]
pub struct Narrator {
    layer: Option<WidgetId>,
    node: Option<SemanticNode>,
}

impl Narrator {
    /// Ciò che va detto dopo un cambiamento, vedere [`crate::Frame::semantics`]. `None` se non è cambiato nulla.
    pub fn update(&mut self, nodes: &[SemanticNode]) -> Option<String> {
        let node = nodes.iter().find(|node| node.focused);
        let layer = match node {
            Some(node) => top(nodes, node),
            // Il livello più in alto che si può usare.
            None => nodes
                .iter()
                .rev()
                .find(|node| node.parent.is_none() && !node.disabled),
        }?;
        let mut parts = Vec::new();
        let is_elsewhere = self.layer != layer.id;
        if is_elsewhere {
            parts.push(layer.spoken());
            if layer.role == Role::Dialog {
                parts.extend(lines(nodes, layer));
            }
        }
        match (node, &self.node) {
            (Some(node), Some(before)) if !is_elsewhere && node.id == before.id => {
                parts.push(node.spoken_change(before));
            }
            (Some(node), _) => parts.push(node.spoken()),
            (None, _) => {}
        }
        self.layer = layer.id;
        self.node = node.cloned();
        parts.retain(|part| !part.is_empty());
        let last = parts.pop()?;
        let mut text = parts
            .iter()
            .fold(String::new(), |text, part| follow(text, part));
        // Di una domanda lunga si accorcia il testo: il componente che risponderebbe a Invio va detto sempre.
        let room = LENGTH.saturating_sub(last.len() + 2);
        if text.len() > room {
            text.truncate(text.floor_char_boundary(room.saturating_sub('…'.len_utf8())));
            text.push('…');
        }
        Some(follow(text, &last))
    }
}

/// Aggiunge una frase. Quella prima può avere già la sua punteggiatura.
fn follow(mut text: String, next: &str) -> String {
    if text.ends_with(['?', '!', ':', '…']) {
        text.push(' ');
    } else if !text.is_empty() {
        text.push_str(". ");
    }
    text.push_str(next);
    text
}

/// Livello che contiene un componente.
fn top<'a>(nodes: &'a [SemanticNode], node: &'a SemanticNode) -> Option<&'a SemanticNode> {
    let mut node = node;
    while let Some(parent) = node.parent {
        node = nodes.get(parent)?;
    }
    Some(node)
}

/// Righe di testo di un livello, senza il suo nome.
fn lines<'a>(
    nodes: &'a [SemanticNode],
    layer: &'a SemanticNode,
) -> impl Iterator<Item = String> + 'a {
    nodes
        .iter()
        .filter(move |node| {
            matches!(node.role, Role::Text | Role::Heading)
                && node.name != layer.name
                && top(nodes, node).is_some_and(|other| other.id == layer.id)
        })
        .map(|node| node.name.trim_end_matches('.').into())
}
