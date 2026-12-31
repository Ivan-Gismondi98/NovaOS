//! Controlli rapidi: rete, volume e versione del sistema, chiesti al gestore delle applicazioni.

use std::time::Duration;

use nova_app_protocol::{Controls, Network, Version, Volume};
use nova_interaction::Operation;
use nova_preferences::{Component, Group, Movable};
use nova_ui::core::{Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::edit::Section;
use crate::layers::{BORDER, MENU};
use crate::notifications::{QUIET, free_width};
use crate::{Command, Menu, State, vpn, wifi};

/// Pulsante della barra che apre i controlli.
pub(crate) const CONTROLS: WidgetId = WidgetId::new("controlli");
/// Il menu finché non si sa nulla del computer.
const WAITING: WidgetId = WidgetId::new("menu-in-attesa");
pub(crate) const VOLUME: WidgetId = WidgetId::new("volume");
pub(crate) const SILENCE: WidgetId = WidgetId::new("silenzio");
/// Apre le Impostazioni.
pub(crate) const ALL_SETTINGS: WidgetId = WidgetId::new("tutte-le-impostazioni");

/// Ogni quanto si rilegge lo stato, mentre i controlli sono aperti.
const PERIOD: Duration = Duration::from_secs(2);
const ICON: f32 = 20.0;
const WIDTH: f32 = 340.0;

/// Ciò che si sa del computer, e ciò che l'utente ha chiesto.
#[derive(Debug, Default)]
pub(crate) struct Quick {
    /// Assente finché il gestore non risponde.
    controls: Option<Controls>,
    is_reading: bool,
    next_reading: Duration,
    /// Volume scelto dall'utente, finché non è quello vero.
    wanted: Option<Volume>,
    /// Volume inviato, in attesa della risposta.
    sent: Option<Volume>,
    /// L'ultimo cambio non è riuscito.
    has_failed: bool,
}

impl Quick {
    fn volume(&self) -> Option<Volume> {
        let volume = self.controls?.volume?;
        Some(self.wanted.unwrap_or(volume))
    }
}

impl State {
    /// I controlli si sono aperti.
    pub(crate) fn show_controls(&mut self) {
        self.quick.has_failed = false;
        self.forget_vpn_refusal();
        self.search_wifi();
        self.quick.next_reading = self.now;
        self.read_controls();
    }

    /// I controlli si vedono, anche solo in anteprima.
    fn shows_controls(&self) -> bool {
        self.menu == Some(Menu::Controls) || self.section() == Some(Section::Controls)
    }

    /// Chiede di nuovo lo stato, se i controlli sono aperti ed è il momento.
    pub(crate) fn read_controls(&mut self) {
        if self.shows_controls() && !self.quick.is_reading && self.quick.next_reading <= self.now {
            self.quick.is_reading = true;
            self.commands.push(Command::ReadControls);
            self.read_vpns();
            self.read_wifi();
        }
    }

    /// Quando rileggere lo stato.
    pub(crate) fn next_reading(&self) -> Option<Duration> {
        (self.shows_controls() && !self.quick.is_reading).then_some(self.quick.next_reading)
    }

    /// Risposta a [`Command::ReadControls`]. Assente se il gestore ha rifiutato.
    pub fn controls_read(&mut self, controls: Option<Controls>) {
        self.quick.is_reading = false;
        self.quick.next_reading = self.now + PERIOD;
        self.quick.controls = Some(controls.unwrap_or_default());
    }

    /// Risposta a [`Command::SetVolume`], con lo stato di ora. Assente se il volume non è cambiato.
    pub fn volume_set(&mut self, controls: Option<Controls>) {
        let sent = self.quick.sent.take();
        self.quick.has_failed = controls.is_none();
        if controls.is_some() {
            self.quick.controls = controls;
        }
        if self.quick.has_failed || self.quick.wanted == sent {
            self.quick.wanted = None;
            if !self.quick.has_failed {
                self.play("interfaccia.volume");
            }
        } else {
            self.send_volume();
        }
    }

    /// Il cursore si muove più in fretta del servizio: si invia un valore alla volta, e alla fine l'ultimo.
    fn send_volume(&mut self) {
        if self.quick.sent.is_none()
            && let Some(volume) = self.quick.wanted
        {
            self.quick.sent = Some(volume);
            self.commands.push(Command::SetVolume(volume));
        }
    }

    fn want(&mut self, volume: Option<Volume>) {
        if volume.is_some() {
            self.quick.wanted = volume;
            self.quick.has_failed = false;
            self.send_volume();
        }
    }

    /// `value` va da zero a uno. Chi alza il volume vuole sentire: il silenzio finisce.
    pub(crate) fn slide_volume(&mut self, value: f32) {
        let level = (value * f32::from(Volume::MAX)).round() as u8;
        if self.quick.volume().is_some() {
            self.want(Volume::new(level, false));
        }
    }

    pub(crate) fn toggle_silence(&mut self) {
        if let Some(volume) = self.quick.volume() {
            self.want(Volume::new(volume.level(), !volume.is_muted));
        }
    }
}

pub(crate) fn row(icon: &'static str, label: &str, value: &str) -> Node {
    Node::row([
        Node::icon(icon, ICON),
        Node::text(label, TextRole::Label),
        Node::spacer(),
        Node::text(value, TextRole::Body).secondary(),
    ])
    .gap(base::SPACE_3)
}

fn version([major, minor, patch]: Version) -> String {
    format!("{major}.{minor}.{patch}")
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Layer {
    let mut rows = vec![Node::text("Controlli rapidi", TextRole::Heading)];
    rows.extend(self::rows(state));
    let missing = "Luminosità, Bluetooth e batteria non sono ancora disponibili.";
    rows.push(Node::paragraph(missing, TextRole::Caption).secondary());
    if state.has_settings() {
        rows.push(Node::menu_item(
            ALL_SETTINGS,
            "Impostazioni",
            state.shortcut(Operation::Settings).as_deref(),
        ));
    }
    let root = Node::column(rows)
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Panel);
    let area = Rect::new(BORDER, BORDER, free_width(state, theme, WIDTH), 0.0);
    // Per chi guarda sono due menu di seguito: quando arriva lo stato il focus torna alla prima riga, che prima
    // mancava. Altrimenti resterebbe su una più in basso.
    let id = if state.quick.controls.is_none() {
        WAITING
    } else {
        MENU
    };
    Layer::new(id, "Controlli rapidi", area, root).modality(Modality::Popup)
}

/// Le righe che l'utente vuole vedere, nel suo ordine.
pub(crate) fn rows(state: &State) -> Vec<Node> {
    let mut rows = Vec::new();
    if state.quick.controls.is_none() {
        rows.push(Node::text("Un momento…", TextRole::Body).secondary());
    }
    let mut last = None;
    for movable in state.order().of(Group::Controls) {
        let added = match movable {
            Movable::Network => network(state),
            Movable::Volume => volume(state),
            Movable::Quiet => {
                let is_quiet = state.notifications.is_quiet;
                vec![Node::switch(QUIET, "Non disturbare", is_quiet)]
            }
            Movable::Version => system(state),
            _ => Vec::new(),
        };
        if added.is_empty() {
            continue;
        }
        // Volume e Non disturbare, quando sono vicini, formano un gruppo.
        let is_sound = |movable| matches!(movable, Movable::Volume | Movable::Quiet);
        if last.is_some_and(|last| !(is_sound(last) && is_sound(movable))) {
            rows.push(Node::separator());
        }
        rows.extend(added);
        last = Some(movable);
    }
    rows
}

fn network(state: &State) -> Vec<Node> {
    let Some(controls) = state.quick.controls else {
        return Vec::new();
    };
    if !state.shows(Component::Network) {
        return if state.has_stopped_vpn() {
            vpn::rows(state)
        } else {
            Vec::new()
        };
    }
    let text = match controls.network {
        Some(Network::Connected) => "Collegata",
        Some(Network::Waiting) => "In attesa di un indirizzo",
        Some(Network::Unplugged) if state.has_wifi() => "Non collegata",
        Some(Network::Unplugged) => "Cavo scollegato",
        None => "Non disponibile",
    };
    let mut rows = vec![row("network", "Rete", text)];
    rows.extend(wifi::rows(state));
    rows.extend(vpn::rows(state));
    rows
}

fn volume(state: &State) -> Vec<Node> {
    let quick = &state.quick;
    let mut rows = Vec::new();
    if quick.controls.is_none() {
        return rows;
    }
    match quick.volume() {
        _ if !state.shows(Component::Volume) => {}
        Some(volume) => {
            let icon = if volume.is_muted {
                "volume-off"
            } else {
                "volume"
            };
            let level = f32::from(volume.level()) / f32::from(Volume::MAX);
            rows.push(
                Node::row([
                    Node::icon(icon, ICON),
                    Node::slider(VOLUME, "Volume", level).width(Length::Fill),
                ])
                .gap(base::SPACE_3),
            );
            rows.push(Node::switch(SILENCE, "Silenzioso", volume.is_muted));
        }
        None => rows.push(row("volume-off", "Volume", "Non disponibile")),
    }
    if quick.has_failed {
        let text = "Il volume non è cambiato: il servizio audio non risponde.";
        rows.push(Node::paragraph(text, TextRole::Body));
    }
    rows
}

fn system(state: &State) -> Vec<Node> {
    let mut rows = Vec::new();
    let Some(controls) = state.quick.controls else {
        return rows;
    };
    if state.shows(Component::Version) {
        let text = match controls.system {
            Some(system) => version(system.version),
            None => "Versione non disponibile".into(),
        };
        rows.push(row("refresh", "NOVA OS", &text));
    }
    // Un aggiornamento pronto si vede comunque.
    if let Some(ready) = controls.system.and_then(|system| system.ready) {
        let text = format!(
            "La versione {} è pronta: si userà dal prossimo riavvio.",
            version(ready)
        );
        rows.push(Node::paragraph(text, TextRole::Body));
    }
    rows
}
