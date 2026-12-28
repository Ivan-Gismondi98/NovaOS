//! Contenuto delle pagine.

use std::time::Duration;

use nova_interaction::Operation;
use nova_permissions::Resource;
use nova_preferences::{Appearance, Preferences, Transparency};
use nova_ui::TransparencyCost;
use nova_ui::core::{Align, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::theme::{Color, DockPlacement, DockSize, MinuteOfDay, Motion, ResolvedTheme, base};

use crate::{Entry, Grant, QUARTERS, Settings, show_time};

pub(crate) const COLOR: WidgetId = WidgetId::new("colore");
pub(crate) const OTHER_COLOR: WidgetId = WidgetId::new("altro-colore");
pub(crate) const LIGHT_FROM: WidgetId = WidgetId::new("chiaro-dalle");
pub(crate) const DARK_FROM: WidgetId = WidgetId::new("scuro-dalle");
pub(crate) const CONTRAST: WidgetId = WidgetId::new("contrasto");
pub(crate) const READER: WidgetId = WidgetId::new("lettore");
pub(crate) const TEXT_SIZE: WidgetId = WidgetId::new("testo");
pub(crate) const DOCK_SIZE: WidgetId = WidgetId::new("dimensione-dock");
pub(crate) const RESET: WidgetId = WidgetId::new("ripristina");
const PERMISSION: WidgetId = WidgetId::new("permesso");
/// Permessi che un'applicazione può chiedere, al massimo.
const RESOURCES: u32 = 32;

/// Passo della dimensione del testo, in percentuale.
pub(crate) const STEP: u16 = 5;
/// Larghezza che basta a una scelta con il testo al 100%.
const CHOICE_WIDTH: f32 = 132.0;
/// Larghezza che basta a un nome e al suo cursore con il testo al 100%.
const ADJUST_WIDTH: f32 = 320.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Look,
    Desktop,
    Screens,
    Gestures,
    Keyboard,
    Sounds,
    Applications,
    Network,
    Vpn,
    Account,
    Time,
    Backups,
    Updates,
    About,
}

impl Page {
    pub const ALL: [Self; 14] = [
        Self::Look,
        Self::Desktop,
        Self::Screens,
        Self::Gestures,
        Self::Keyboard,
        Self::Sounds,
        Self::Applications,
        Self::Network,
        Self::Vpn,
        Self::Account,
        Self::Time,
        Self::Backups,
        Self::Updates,
        Self::About,
    ];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Look => "Aspetto",
            Self::Desktop => "Scrivania",
            Self::Screens => "Schermi ed energia",
            Self::Gestures => "Interazione e gesti",
            Self::Keyboard => "Tastiera",
            Self::Sounds => "Suoni",
            Self::Applications => "Applicazioni e permessi",
            Self::Network => "Rete",
            Self::Vpn => "VPN",
            Self::Account => "Account",
            Self::Time => "Data e ora",
            Self::Backups => "Copie di sicurezza",
            Self::Updates => "Aggiornamenti",
            Self::About => "Informazioni",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Look => "palette",
            Self::Desktop => "home",
            Self::Screens => "display",
            Self::Gestures => "pointer",
            Self::Keyboard => "keyboard",
            Self::Sounds => "volume",
            Self::Applications => "shield",
            Self::Network => "network",
            Self::Vpn => "vpn",
            Self::Account => "user",
            Self::Time => "clock",
            Self::Backups => "drive",
            Self::Updates => "refresh",
            Self::About => "info",
        }
    }

    /// Valori iniziali delle preferenze di questa pagina.
    pub(crate) fn initial(self) -> &'static str {
        match self {
            Self::Look => {
                "tema-chiaro = pure\ntema-scuro = cosmic\naspetto = chiaro\nchiaro-dalle = 07:00\n\
                 scuro-dalle = 19:00\ncolore = tema\ncontrasto = normale\ntesto = 100%\nlettore-schermo = spento\nmovimento = completo\n\
                 trasparenza = auto\n"
            }
            Self::Desktop => "dock = tema\ndimensione-dock = 100%\nblocco-automatico = 10\n",
            Self::Screens => "ingrandimento = 100%\nspegni-schermo = 15\n",
            Self::Time => "fuso-orario = Europe/Rome\n",
            Self::Gestures
            | Self::Keyboard
            | Self::Sounds
            | Self::Applications
            | Self::Network
            | Self::Vpn
            | Self::Account
            | Self::Backups
            | Self::Updates
            | Self::About => "",
        }
    }
}

/// Preferenza con pochi valori possibili.
pub(crate) struct Choice {
    pub(crate) id: WidgetId,
    pub(crate) name: &'static str,
    title: &'static str,
    /// Valore e nome per l'utente.
    pub(crate) values: &'static [(&'static str, &'static str)],
    selected: fn(&Preferences) -> usize,
}

const MODE: Choice = Choice {
    id: WidgetId::new("modalita"),
    name: "aspetto",
    title: "Modalità",
    values: &[
        ("chiaro", "Chiara"),
        ("scuro", "Scura"),
        ("automatico", "Automatica"),
    ],
    selected: |preferences| match preferences.appearance {
        Appearance::Light => 0,
        Appearance::Dark => 1,
        Appearance::Automatic => 2,
    },
};
const DARK_THEME: Choice = Choice {
    id: WidgetId::new("tema-scuro"),
    name: "tema-scuro",
    title: "Tema scuro",
    values: &[("cosmic", "NOVA Cosmic"), ("deep-blue", "NOVA Deep Blue")],
    selected: |preferences| usize::from(preferences.dark_theme.0 == "deep-blue"),
};
pub(crate) const ZOOM: Choice = Choice {
    id: WidgetId::new("ingrandimento"),
    name: "ingrandimento",
    title: "Dimensione di tutto",
    values: &[
        ("100%", "Consigliata"),
        ("125%", "125%"),
        ("150%", "150%"),
        ("200%", "200%"),
    ],
    selected: |preferences| match preferences.zoom {
        ..=100 => 0,
        101..=125 => 1,
        126..=150 => 2,
        _ => 3,
    },
};
const MOTION: Choice = Choice {
    id: WidgetId::new("movimento"),
    name: "movimento",
    title: "Animazioni",
    values: &[
        ("completo", "Complete"),
        ("ridotto", "Ridotte"),
        ("spento", "Nessuna"),
    ],
    selected: |preferences| match preferences.motion {
        Motion::Full => 0,
        Motion::Reduced => 1,
        Motion::Off => 2,
    },
};
const TRANSPARENCY: Choice = Choice {
    id: WidgetId::new("trasparenza"),
    name: "trasparenza",
    title: "Trasparenza",
    values: &[("auto", "Auto"), ("accesa", "Accesa"), ("spenta", "Spenta")],
    selected: |preferences| match preferences.transparency {
        Transparency::Auto => 0,
        Transparency::On => 1,
        Transparency::Off => 2,
    },
};
const DOCK: Choice = Choice {
    id: WidgetId::new("dock"),
    name: "dock",
    title: "Posizione del dock",
    values: &[
        ("tema", "Decide il tema"),
        ("basso", "In basso"),
        ("lato", "A sinistra"),
    ],
    selected: |preferences| match preferences.dock {
        None => 0,
        Some(DockPlacement::Bottom) => 1,
        Some(DockPlacement::Side) => 2,
    },
};
/// Minuti senza usare il computer, come nel file delle preferenze.
const DELAYS: [(&str, &str); 6] = [
    ("1", "Dopo 1 minuto"),
    ("5", "Dopo 5 minuti"),
    ("10", "Dopo 10 minuti"),
    ("15", "Dopo 15 minuti"),
    ("30", "Dopo 30 minuti"),
    ("mai", "Mai"),
];

/// Posizione in [`DELAYS`].
fn delay(minutes: Option<u8>) -> usize {
    match minutes {
        Some(1) => 0,
        Some(5) => 1,
        Some(10) => 2,
        Some(15) => 3,
        Some(_) => 4,
        None => 5,
    }
}

const LOCK: Choice = Choice {
    id: WidgetId::new("blocco"),
    name: "blocco-automatico",
    title: "Blocca lo schermo se non lo uso",
    values: &DELAYS,
    selected: |preferences| delay(preferences.lock_after),
};
pub(crate) const SLEEP: Choice = Choice {
    id: WidgetId::new("spegnimento"),
    name: "spegni-schermo",
    title: "Spegni lo schermo se non lo uso",
    values: &DELAYS,
    selected: |preferences| delay(preferences.sleep_after),
};
pub(crate) const CHOICES: &[Choice] = &[
    MODE,
    DARK_THEME,
    ZOOM,
    MOTION,
    TRANSPARENCY,
    DOCK,
    LOCK,
    SLEEP,
];

/// Colori proposti: nome, valore e campione.
pub(crate) const COLORS: [(&str, &str, Option<Color>); 6] = [
    ("Del tema", "tema", None),
    ("Blu", "#1f6feb", Some(Color::rgb(0x1f, 0x6f, 0xeb))),
    ("Verde", "#1a7f37", Some(Color::rgb(0x1a, 0x7f, 0x37))),
    ("Viola", "#8250df", Some(Color::rgb(0x82, 0x50, 0xdf))),
    ("Rosa", "#bf3989", Some(Color::rgb(0xbf, 0x39, 0x89))),
    ("Arancione", "#bc4c00", Some(Color::rgb(0xbc, 0x4c, 0x00))),
];

/// Identifica l'interruttore di un permesso, dalle posizioni dell'applicazione e del permesso.
#[must_use]
pub fn permission_id(application: usize, index: usize) -> WidgetId {
    PERMISSION.item(application as u32 * RESOURCES + index as u32)
}

/// Titolo di un gruppo di componenti.
pub(crate) fn heading(text: &str) -> Node {
    Node::text(text, TextRole::Heading)
}

pub(crate) fn caption(text: impl Into<String>) -> Node {
    Node::row([Node::paragraph(text, TextRole::Caption).secondary()])
}

/// Scelte affiancate, in righe piene quanto lo spazio permette.
pub(crate) fn arrange(nodes: Vec<Node>, theme: &ResolvedTheme, width: f32) -> Node {
    let most = (width / (CHOICE_WIDTH * theme.text_scale.factor())) as usize;
    let count = nodes.len();
    let columns = (1..=most.min(count)).rev();
    let mut columns = columns.filter(|columns| count.is_multiple_of(*columns));
    let columns = columns.next().unwrap_or(1);
    let rows: Vec<Node> = nodes
        .chunks(columns)
        .map(|row| Node::row(row).gap(base::SPACE_2))
        .collect();
    Node::column(rows)
}

pub(crate) fn choice(
    choice: &Choice,
    preferences: &Preferences,
    theme: &ResolvedTheme,
    width: f32,
) -> Node {
    let selected = (choice.selected)(preferences);
    let nodes = (0..).zip(choice.values).map(|(index, (_, name))| {
        Node::radio(choice.id.item(index), *name, selected == index as usize)
    });
    group([
        heading(choice.title),
        arrange(nodes.collect(), theme, width),
    ])
}

pub(crate) fn group(nodes: impl Into<Vec<Node>>) -> Node {
    Node::column(nodes).gap(base::SPACE_1)
}

/// Nome e cursore sulla stessa riga. Con il testo grande il nome va sopra, così si legge tutto.
pub(crate) fn adjust(label: &str, slider: Node, theme: &ResolvedTheme, width: f32) -> Node {
    if width < ADJUST_WIDTH * theme.text_scale.factor() {
        return Node::column([Node::paragraph(label, TextRole::Body), slider]);
    }
    Node::row([
        Node::text(label, TextRole::Body).width(Length::Fill),
        slider,
    ])
    .gap(base::SPACE_3)
}

fn time(id: WidgetId, label: &str, time: MinuteOfDay, theme: &ResolvedTheme, width: f32) -> Node {
    let value = f32::from(time.minutes() / 15) / QUARTERS;
    let slider = Node::slider(id, label, value).value_text(show_time(time));
    adjust(label, slider, theme, width)
}

/// Nome e valore di qualcosa che non si può cambiare.
pub(crate) fn fact(name: &str, value: &str) -> Node {
    Node::row([
        Node::text(name, TextRole::Body)
            .secondary()
            .width(Length::Fill),
        Node::text(value, TextRole::Body).width(Length::Fill),
    ])
}

/// Il servizio delle preferenze non risponde.
pub(crate) fn unavailable() -> Vec<Node> {
    vec![
        Node::paragraph("Le preferenze non sono disponibili.", TextRole::Body),
        Node::row([Node::button(RESET, "Riprova", ButtonStyle::Primary)]),
    ]
}

pub(crate) fn reset() -> Node {
    Node::row([Node::button(
        RESET,
        "Ripristina i valori iniziali",
        ButtonStyle::Secondary,
    )])
}

/// Nome di un permesso per l'utente.
fn resource_name(resource: Resource) -> &'static str {
    match resource {
        Resource::Documents => "Leggere i documenti",
        Resource::DocumentChanges => "Modificare i documenti",
        Resource::RemovableStorage => "Usare dischi e chiavette",
        Resource::Network => "Usare la rete",
        Resource::Microphone => "Ascoltare dal microfono",
        Resource::Camera => "Usare la fotocamera",
        Resource::Screen => "Leggere lo schermo",
        Resource::Clipboard => "Leggere gli appunti copiati altrove",
        Resource::Location => "Conoscere la posizione",
        Resource::Devices => "Usare dispositivi USB",
        Resource::Gpu => "Usare la scheda grafica",
        Resource::Credentials => "Usare le credenziali salvate",
        Resource::Notifications => "Inviare notifiche",
        Resource::Background => "Restare attiva senza finestre",
        Resource::Listening => "Ricevere collegamenti da altri computer",
        Resource::LocalNetwork => "Raggiungere i dispositivi vicini",
    }
}

fn application((number, entry): (usize, &Entry)) -> Node {
    let mut nodes = vec![heading(&entry.title)];
    if entry.permissions.is_empty() {
        nodes.push(caption("Non chiede permessi."));
    }
    for (index, permission) in entry.permissions.iter().enumerate() {
        let is_allowed = permission.grant == Grant::Allowed;
        let name = resource_name(permission.resource);
        let switch = Node::switch(permission_id(number, index), name, is_allowed)
            .disabled(permission.grant == Grant::SessionOnly);
        nodes.push(switch);
        let reason = match permission.grant {
            Grant::SessionOnly => {
                format!(
                    "{} Si concede solo quando l'applicazione lo chiede.",
                    permission.reason
                )
            }
            Grant::Undecided => format!("{} Non hai ancora scelto.", permission.reason),
            Grant::Allowed | Grant::Denied => permission.reason.clone(),
        };
        nodes.push(caption(reason));
    }
    group(nodes)
}

/// Millisecondi con un decimale.
fn milliseconds(time: Duration) -> String {
    let tenths = (time.as_micros() + 50) / 100;
    format!("{},{} ms", tenths / 10, tenths % 10)
}

/// Che cosa comporta la trasparenza su questo computer.
fn transparency(preferences: &Preferences, cost: Option<TransparencyCost>) -> String {
    let mut text = String::from("Finestre e pannelli lasciano intravedere lo sfondo.");
    if let Some(cost) = cost {
        let [without, with, limit] = [cost.without, cost.with, cost.limit].map(milliseconds);
        let more = milliseconds(cost.with.saturating_sub(cost.without));
        text += &format!(
            " Su questo computer ogni immagine a schermo intero richiede {with} invece di {without}: {more} in più."
        );
        if preferences.transparency == Transparency::Auto {
            let choice = if cost.is_affordable() {
                "la accende perché non supera"
            } else {
                "la spegne perché supera"
            };
            text += &format!(" Auto {choice} {limit}, metà del tempo tra due immagini.");
        }
    }
    if preferences.increased_contrast {
        text += " Con il contrasto aumentato resta sempre spenta.";
    }
    text
}

fn dock_size(size: DockSize) -> Node {
    Node::slider(DOCK_SIZE, "Dimensione del dock", size.position())
        .steps(DockSize::STEPS)
        .value_text(format!("{}%", size.percent()))
}

impl Settings {
    /// Un suggerimento con la scorciatoia che l'utente ha scelto. Senza scorciatoia resta solo `after`.
    fn hint(&self, before: &str, operation: Operation, after: &str) -> Node {
        let gestures = self.gestures.as_ref();
        let shortcut = gestures.and_then(|gestures| gestures.shortcut(operation));
        let start = shortcut.map(|shortcut| format!("{before}: {}.", shortcut.label()));
        caption(
            format!("{}{after}", start.unwrap_or_default())
                .trim()
                .to_owned(),
        )
    }

    pub(crate) fn show_page(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        match (self.page, &self.preferences) {
            (Page::Look | Page::Desktop | Page::Screens | Page::Time, None) => unavailable(),
            (Page::Look, Some(preferences)) => self.look(preferences, theme, width),
            (Page::Desktop, Some(preferences)) => vec![
                choice(&DOCK, preferences, theme, width),
                caption("Il tema NOVA Cosmic lo mette a sinistra, gli altri in basso."),
                adjust(
                    "Dimensione del dock",
                    dock_size(preferences.dock_size),
                    theme,
                    width,
                ),
                self.hint(
                    "Per vedere il dock mentre cambia, o riordinare le applicazioni",
                    Operation::EditMode,
                    "",
                ),
                choice(&LOCK, preferences, theme, width),
                self.hint(
                    "Per bloccarlo subito",
                    Operation::LockScreen,
                    " Un ospite non ha una password, quindi non può.",
                ),
                reset(),
            ],
            (Page::Screens, Some(preferences)) => self.show_screens(preferences, theme, width),
            (Page::Time, Some(preferences)) => self.show_zone(preferences, theme, width),
            (Page::Gestures, _) => self.show_gestures(theme, width),
            (Page::Keyboard, _) => self.show_shortcuts(theme, width),
            (Page::Sounds, _) => self.show_sounds(theme, width),
            (Page::Applications, _) => {
                let mut nodes = vec![caption(
                    "Un permesso cambiato vale dal prossimo avvio dell'applicazione.",
                )];
                nodes.extend(self.applications.iter().enumerate().map(application));
                if self.applications.is_empty() {
                    nodes.push(Node::paragraph(
                        "Non ci sono applicazioni installate.",
                        TextRole::Body,
                    ));
                }
                nodes
            }
            (Page::Backups, _) => self.show_backups(theme),
            (Page::Network, _) => self.show_network(theme, width),
            (Page::Vpn, _) => self.show_vpn(theme),
            (Page::Updates, _) => self.show_updates(theme),
            (Page::Account, _) => self.show_account(theme, width),
            (Page::About, _) => {
                let facts = self.facts.iter().map(|(name, value)| fact(name, value));
                facts.collect()
            }
        }
    }

    fn look(&self, preferences: &Preferences, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let mut nodes = vec![choice(&MODE, preferences, theme, width)];
        if preferences.appearance == Appearance::Automatic {
            nodes.push(group([
                time(
                    LIGHT_FROM,
                    "Chiara dalle",
                    preferences.light_from,
                    theme,
                    width,
                ),
                time(
                    DARK_FROM,
                    "Scura dalle",
                    preferences.dark_from,
                    theme,
                    width,
                ),
                caption("Conta l'ora del luogo scelto in «Data e ora»."),
            ]));
        }
        nodes.push(choice(&DARK_THEME, preferences, theme, width));
        nodes.push(self.colors(preferences, theme, width));
        let scale = preferences.text_scale;
        nodes.push(group([
            heading("Lettura"),
            Node::switch(
                CONTRAST,
                "Contrasto aumentato",
                preferences.increased_contrast,
            ),
            Node::switch(READER, "Lettore dello schermo", preferences.reads_aloud),
            caption("Dice a voce ciò che stai usando. Ctrl+Sistema+Invio lo accende e lo spegne anche prima dell'accesso."),
            adjust(
                "Dimensione del testo",
                Node::slider(TEXT_SIZE, "Dimensione del testo", scale.factor() - 1.0)
                    .value_text(format!("{}%", scale.percent())),
                theme,
                width,
            ),
        ]));
        nodes.push(choice(&MOTION, preferences, theme, width));
        nodes.push(group([
            choice(&TRANSPARENCY, preferences, theme, width),
            caption(transparency(preferences, self.cost)),
        ]));
        nodes.push(reset());
        nodes
    }

    fn colors(&self, preferences: &Preferences, theme: &ResolvedTheme, width: f32) -> Node {
        let nodes = (0..).zip(COLORS).map(|(index, (name, _, color))| {
            let radio = Node::radio(COLOR.item(index), name, preferences.accent == color);
            match color {
                Some(color) => radio.sample(color),
                None => radio,
            }
        });
        let other = match preferences.accent {
            Some(color) if !COLORS.iter().any(|(_, _, known)| *known == Some(color)) => {
                format!("In uso: #{:02x}{:02x}{:02x}", color.r, color.g, color.b)
            }
            _ => "Un altro colore, come #1f6feb".into(),
        };
        group([
            heading("Colore"),
            arrange(nodes.collect(), theme, width),
            Node::row(
                [Node::field(OTHER_COLOR, "Altro colore", other, &self.color)
                    .error(self.color_error.clone())],
            )
            .align(Align::Start),
        ])
    }
}
