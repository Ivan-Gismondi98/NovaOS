//! Come un utente vuole usare mouse, tasti e gesti.

use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::RangeInclusive;
use core::{fmt, iter};

use nova_display_protocol::KeyboardLayout;
use nova_interaction::{
    Assistance, Binding, Button, Context, Direction, Engine, Interaction, Operation, Preset,
    Profile, Scope,
};

use crate::text::{VERSION, line, lines, number};
use crate::{Error, MAX_TEXT};

const PRESET: &str = "profilo";
const NATURAL_SCROLL: &str = "scorrimento-naturale";
const DOUBLE_CLICK: &str = "doppio-clic";
const TIME: &str = "durate";
const MOVEMENT: &str = "movimento";
const SIMPLE: &str = "solo-gesti-semplici";
const GESTURE: &str = "gesto";
/// Lo stesso, in una sola applicazione.
const OWN_GESTURE: &str = "gesto-in";
const TITLE: &str = "titolo";
const SHORTCUT: &str = "tasti";
const KEYBOARD: &str = "tastiera";
const POINTER: &str = "velocita-puntatore";
const PRESS: &str = "pressione";
const PRESS_TIME: &str = "tempo-pressione";
const LONGER_PRESS: &str = "pressione-lunga";
const LONGER_PRESS_TIME: &str = "tempo-pressione-lunga";
/// Dipendono dalla persona, dalla tastiera o dal mouse, non dal modo di lavorare: un profilo salvato non le contiene.
const PERSONAL: [&str; 5] = [TIME, MOVEMENT, SIMPLE, KEYBOARD, POINTER];
/// Al posto della combinazione, per un'operazione senza scorciatoia.
const NO_SHORTCUT: &str = "nessuna";
/// Al posto dell'operazione, per un gesto che in un'applicazione torna a fare ciò che fa altrove.
const AS_ELSEWHERE: &str = "come-altrove";

const KEYBOARDS: [(&str, KeyboardLayout); 12] = [
    ("italiana", KeyboardLayout::Italian),
    ("americana", KeyboardLayout::American),
    ("britannica", KeyboardLayout::British),
    ("francese", KeyboardLayout::French),
    ("spagnola", KeyboardLayout::Spanish),
    ("tedesca", KeyboardLayout::German),
    ("polacca", KeyboardLayout::Polish),
    ("greca", KeyboardLayout::Greek),
    ("russa", KeyboardLayout::Russian),
    ("ucraina", KeyboardLayout::Ukrainian),
    ("ebraica", KeyboardLayout::Hebrew),
    ("araba", KeyboardLayout::Arabic),
];

const PRESETS: [(&str, Preset); 4] = [
    ("standard", Preset::Standard),
    ("macos", Preset::MacosLike),
    ("tocco", Preset::Touch),
    ("minimo", Preset::Minimal),
];

/// Gesti a cui l'utente può assegnare un'operazione.
const SWIPES: [(u8, Direction); 8] = [
    (3, Direction::Up),
    (3, Direction::Down),
    (3, Direction::Left),
    (3, Direction::Right),
    (4, Direction::Up),
    (4, Direction::Down),
    (4, Direction::Left),
    (4, Direction::Right),
];

/// Clic sul titolo di una finestra a cui l'utente può assegnare un'operazione. Il clic sinistro la porta davanti e la
/// sposta: non si cambia.
const TITLE_CLICKS: [Interaction; 3] = [
    Interaction::click(Button::Left, 2),
    Interaction::click(Button::Middle, 1),
    Interaction::click(Button::Right, 1),
];

/// Operazioni di un clic sul titolo. Chiudere non c'è: un clic si fa anche per errore.
const TITLE_OPERATIONS: [Operation; 6] = [
    Operation::Nothing,
    Operation::MaximizeWindow,
    Operation::FullScreen,
    Operation::MinimizeWindow,
    Operation::TileLeft,
    Operation::TileRight,
];

/// Operazioni di una pressione prolungata sul dock o sulla barra. Nessuna elimina o chiude qualcosa: ci si può arrivare
/// per errore.
const PRESS_OPERATIONS: [Operation; 7] = [
    Operation::Nothing,
    Operation::EditMode,
    Operation::Launcher,
    Operation::WindowOverview,
    Operation::Notifications,
    Operation::QuickControls,
    Operation::Settings,
];
/// Millisecondi di una pressione prolungata. Una più breve si confonderebbe con un clic. Vale anche per il tempo in più
/// che serve ad arrivare al secondo grado: i due non si possono scambiare.
pub const PRESS_TIMES: RangeInclusive<u32> = 500..=10_000;
/// Il secondo grado della pressione, in ogni profilo.
const LONGER: (Operation, u32) = (Operation::Nothing, 3000);
/// Percentuali del movimento del mouse. Meno lascerebbe un puntatore quasi fermo, difficile da riportare indietro.
pub const POINTER_SPEEDS: RangeInclusive<u16> = 25..=300;
const POINTER_SPEED: u16 = 100;

/// Operazioni di cui l'utente può scegliere la scorciatoia: quelle che il servizio grafico e la scrivania eseguono.
const SHORTCUTS: [Operation; 23] = [
    Operation::Search,
    Operation::ClipboardHistory,
    Operation::Launcher,
    Operation::TopBar,
    Operation::Dock,
    Operation::Settings,
    Operation::Notifications,
    Operation::QuickControls,
    Operation::EditMode,
    Operation::Screenshot,
    Operation::LockScreen,
    Operation::WindowOverview,
    Operation::NextWindow,
    Operation::PreviousDesktop,
    Operation::NextDesktop,
    Operation::MaximizeWindow,
    Operation::FullScreen,
    Operation::MinimizeWindow,
    Operation::TileLeft,
    Operation::TileRight,
    Operation::MoveWindow,
    Operation::ResizeWindow,
    Operation::CloseWindow,
];

/// Da dove vengono le scelte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// File dell'utente, anche di un'altra versione.
    File,
    /// Profilo salvato, anche di un'altra versione o di un altro computer.
    Profile,
    /// L'utente le cambia ora.
    Change,
}

/// Perché un profilo salvato non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileError {
    /// Numero della prima riga non valida, da 1.
    Line(usize),
    /// Righe valide che insieme non si possono applicare, oppure testo troppo lungo.
    Whole,
}

/// Un profilo del sistema, con ciò che l'utente ha cambiato. È sempre utilizzabile: chi lo modifica passa da
/// [`Self::changed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gestures {
    preset: Preset,
    natural_scroll: bool,
    /// Millisecondi tra i due clic.
    double_click: u32,
    assistance: Assistance,
    keyboard: KeyboardLayout,
    /// Percentuale.
    pointer_speed: u16,
    /// Solo quelli diversi dal profilo.
    swipes: Vec<(Interaction, Operation)>,
    /// Quelli che l'utente ha scelto per una sola applicazione, di cui c'è l'identificativo.
    own_swipes: Vec<(String, Interaction, Operation)>,
    /// Solo quelli diversi dall'inizio.
    titles: Vec<(Interaction, Operation)>,
    /// Pressione prolungata sul dock e sulla barra, e millisecondi che deve durare.
    press: (Operation, u32),
    /// Continuando a premere. I millisecondi si aggiungono a quelli di `press`.
    longer_press: (Operation, u32),
    /// Solo quelle diverse dal profilo. `None` se l'utente l'ha tolta.
    shortcuts: Vec<(Operation, Option<Interaction>)>,
}

impl Default for Gestures {
    fn default() -> Self {
        Self::new(Preset::Standard)
    }
}

impl Gestures {
    /// Un profilo del sistema, senza modifiche.
    #[must_use]
    pub fn new(preset: Preset) -> Self {
        let profile = preset.profile();
        Self {
            preset,
            natural_scroll: profile.natural_scroll,
            double_click: profile.thresholds.double_click,
            assistance: Assistance::default(),
            keyboard: KeyboardLayout::default(),
            pointer_speed: POINTER_SPEED,
            swipes: Vec::new(),
            own_swipes: Vec::new(),
            titles: Vec::new(),
            press: initial_press(&profile),
            longer_press: LONGER,
            shortcuts: Vec::new(),
        }
    }

    #[must_use]
    pub fn preset(&self) -> Preset {
        self.preset
    }

    #[must_use]
    pub fn natural_scroll(&self) -> bool {
        self.natural_scroll
    }

    #[must_use]
    pub fn double_click(&self) -> u32 {
        self.double_click
    }

    #[must_use]
    pub fn assistance(&self) -> Assistance {
        self.assistance
    }

    #[must_use]
    pub fn keyboard(&self) -> KeyboardLayout {
        self.keyboard
    }

    /// Di quanto il puntatore segue il mouse, in percentuale tra quelle di [`POINTER_SPEEDS`].
    #[must_use]
    pub fn pointer_speed(&self) -> u16 {
        self.pointer_speed
    }

    /// Gesti a cui si può assegnare un'operazione.
    pub fn swipes() -> impl Iterator<Item = Interaction> {
        SWIPES
            .iter()
            .map(|(fingers, direction)| Interaction::swipe(*fingers, *direction))
    }

    /// Operazione di un gesto, [`Operation::Nothing`] se non ne ha una.
    #[must_use]
    pub fn operation(&self, gesture: Interaction) -> Operation {
        let own = self.swipes.iter().find(|(own, _)| *own == gesture);
        own.map(|(_, operation)| *operation)
            .or_else(|| self.preset.profile().find(&Scope::EVERYWHERE, gesture))
            .unwrap_or(Operation::Nothing)
    }

    /// Operazione che l'utente ha scelto per un gesto in una sola applicazione. `None` se lì fa ciò che fa altrove.
    #[must_use]
    pub fn own_operation(&self, application: &str, gesture: Interaction) -> Option<Operation> {
        let mut own = self.own_swipes.iter();
        own.find(|(name, own, _)| name == application && *own == gesture)
            .map(|(.., operation)| *operation)
    }

    /// Identificativi delle applicazioni con gesti propri, e quanti ne hanno.
    #[must_use]
    pub fn applications(&self) -> Vec<(&str, usize)> {
        let mut found: Vec<(&str, usize)> = Vec::new();
        for (name, ..) in &self.own_swipes {
            match found.iter_mut().find(|(known, _)| known == name) {
                Some((_, count)) => *count += 1,
                None => found.push((name, 1)),
            }
        }
        found
    }

    /// Clic sul titolo di una finestra a cui si può assegnare un'operazione.
    pub fn title_clicks() -> impl Iterator<Item = Interaction> {
        TITLE_CLICKS.into_iter()
    }

    /// Operazioni che un clic sul titolo può avere.
    pub fn title_operations() -> impl Iterator<Item = Operation> {
        TITLE_OPERATIONS.into_iter()
    }

    /// Che cosa fa un clic sul titolo di una finestra.
    #[must_use]
    pub fn title_operation(&self, click: Interaction) -> Operation {
        let own = self.titles.iter().find(|(own, _)| *own == click);
        own.map_or_else(|| initial_title(click), |(_, operation)| *operation)
    }

    /// Operazioni di cui si può scegliere la scorciatoia.
    pub fn shortcuts() -> impl Iterator<Item = Operation> {
        SHORTCUTS.into_iter()
    }

    /// Scorciatoia con cui si raggiunge un'operazione.
    #[must_use]
    pub fn shortcut(&self, operation: Operation) -> Option<Interaction> {
        let own = self.shortcuts.iter().find(|(own, _)| *own == operation);
        own.map_or_else(
            || initial_shortcut(self.preset, operation),
            |(_, shortcut)| *shortcut,
        )
    }

    /// Operazione che usa già una scorciatoia, anche se non è tra quelle che si possono cambiare.
    #[must_use]
    pub fn user_of(&self, shortcut: Interaction) -> Option<Operation> {
        self.profile().find(&Scope::EVERYWHERE, shortcut)
    }

    /// Vero se una combinazione si può assegnare: con altre un'applicazione perderebbe le proprie, come Ctrl+C.
    #[must_use]
    pub fn is_assignable(shortcut: Interaction) -> bool {
        let Interaction::Shortcut { modifiers, .. } = shortcut else {
            return false;
        };
        (modifiers.system || modifiers.control && modifiers.alt)
            && !Interaction::RESERVED.contains(&shortcut)
    }

    /// Operazioni che una pressione prolungata può avere.
    pub fn press_operations() -> impl Iterator<Item = Operation> {
        PRESS_OPERATIONS.into_iter()
    }

    /// Che cosa fa una pressione prolungata sul dock o sulla barra.
    #[must_use]
    pub fn press_operation(&self) -> Operation {
        self.press.0
    }

    /// Millisecondi che deve durare, prima di [`Self::assistance`].
    #[must_use]
    pub fn press_time(&self) -> u32 {
        self.press.1
    }

    /// Che cosa fa una pressione che continua dopo la prima, e quanti millisecondi in più deve durare.
    #[must_use]
    pub fn longer_press(&self) -> (Operation, u32) {
        self.longer_press
    }

    /// Gradi della pressione prolungata che l'utente usa: operazione e millisecondi dall'inizio dopo i quali rilasciare
    /// la esegue. Il primo è il più breve.
    pub fn presses(&self) -> impl Iterator<Item = (Operation, u32)> {
        let percent = u32::from(self.assistance.time_percent);
        let (operation, more) = self.longer_press;
        [self.press, (operation, self.press.1 + more)]
            .into_iter()
            .filter(|(operation, _)| *operation != Operation::Nothing)
            .map(move |(operation, time)| (operation, time * percent / 100))
    }

    /// Vero se l'utente ha cambiato qualcosa che un altro profilo riporterebbe all'inizio.
    #[must_use]
    pub fn is_customized(&self) -> bool {
        *self != self.with_preset(self.preset)
    }

    /// Il profilo del sistema, con ciò che dipende dalla persona, dalla tastiera o dal mouse.
    fn with_preset(&self, preset: Preset) -> Self {
        Self {
            assistance: self.assistance,
            keyboard: self.keyboard,
            pointer_speed: self.pointer_speed,
            ..Self::new(preset)
        }
    }

    fn profile(&self) -> Profile {
        let mut profile = self.preset.profile();
        profile.natural_scroll = self.natural_scroll;
        profile.thresholds.double_click = self.double_click;
        for (gesture, operation) in &self.swipes {
            profile.assign(Scope::EVERYWHERE, *gesture, Some(*operation));
        }
        for (application, gesture, operation) in &self.own_swipes {
            let scope = Scope {
                application: Some(application.clone()),
                context: None,
            };
            profile.assign(scope, *gesture, Some(*operation));
        }
        for (operation, _) in &self.shortcuts {
            profile.bindings.retain(|binding| {
                binding.operation != *operation
                    || !matches!(binding.interaction, Interaction::Shortcut { .. })
            });
        }
        // Dopo averle tolte tutte, così due operazioni si possono scambiare.
        for (operation, shortcut) in &self.shortcuts {
            profile.bindings.extend(shortcut.map(|interaction| Binding {
                scope: Scope::EVERYWHERE,
                interaction,
                operation: *operation,
            }));
        }
        profile
    }

    /// Le regole da applicare.
    pub fn engine(&self) -> Result<Engine, Error> {
        Engine::new(self.profile(), self.assistance).map_err(|_| Error::Value)
    }

    /// Legge un file. Una riga sconosciuta si tralascia: può venire da una versione più recente.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        let mut lines = lines(text);
        if lines.next() != Some(Ok(VERSION)) {
            return Err(Error::Version);
        }
        Self::default().apply(lines, Source::File)
    }

    /// Il testo di un profilo da salvare o da portare su un altro computer.
    #[must_use]
    pub fn to_profile(&self) -> String {
        let text = self.to_string();
        let lines = text
            .split_inclusive('\n')
            .filter(|text| !matches!(line(text), Some(Ok((name, _))) if PERSONAL.contains(&name)));
        lines.collect()
    }

    /// Le scelte che si avrebbero con un profilo salvato, che vale per intero o per nulla: può venire da altri.
    pub fn with_profile(&self, text: &str) -> Result<Self, ProfileError> {
        if text.len() > MAX_TEXT {
            return Err(ProfileError::Whole);
        }
        let number = Cell::new(1);
        let mut lines = (1..).zip(text.lines()).filter_map(|(index, text)| {
            number.set(index);
            line(text)
        });
        if lines.next() != Some(Ok(VERSION)) {
            return Err(ProfileError::Line(number.get()));
        }
        let allowed = lines.map(|line| match line {
            Ok((name, _)) if PERSONAL.contains(&name) => Err(Error::Name),
            line => line,
        });
        // Dopo l'ultima riga gli errori riguardano l'insieme.
        let end = iter::from_fn(|| {
            number.set(0);
            None
        });
        let own = self.with_preset(Preset::Standard);
        own.apply(allowed.chain(end), Source::Profile)
            .map_err(|_| match number.get() {
                0 => ProfileError::Whole,
                line => ProfileError::Line(line),
            })
    }

    /// Applica alcune scelte, tutte o nessuna. Il testo non indica la versione. Un profilo nuovo toglie le modifiche
    /// al precedente, ma non le scelte di accessibilità.
    pub fn changed(&self, text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        self.clone().apply(lines(text), Source::Change)
    }

    fn apply<'a>(
        mut self,
        lines: impl Iterator<Item = Result<(&'a str, &'a str), Error>>,
        source: Source,
    ) -> Result<Self, Error> {
        let mut seen = Vec::new();
        for line in lines {
            let (name, value) = line?;
            // Un gesto o una scorciatoia possono comparire più volte, ma per gesti o operazioni diverse.
            let key = if [GESTURE, TITLE, SHORTCUT].contains(&name) {
                value.split_once(' ').map_or(value, |(gesture, _)| gesture)
            } else if name == OWN_GESTURE {
                value.rsplit_once(' ').map_or(value, |(gesture, _)| gesture)
            } else {
                name
            };
            if seen.contains(&key) {
                return Err(Error::Line);
            }
            seen.push(key);
            match name {
                PRESET => {
                    let found = PRESETS.iter().find(|(known, _)| *known == value);
                    let (_, preset) = found.ok_or(Error::Value)?;
                    self = self.with_preset(*preset);
                }
                NATURAL_SCROLL => self.natural_scroll = switch(value)?,
                DOUBLE_CLICK => self.double_click = number(value).ok_or(Error::Value)?.into(),
                TIME => self.assistance.time_percent = percent(value)?,
                MOVEMENT => self.assistance.movement_percent = percent(value)?,
                SIMPLE => self.assistance.simple_only = switch(value)?,
                GESTURE => {
                    let (gesture, operation) = value.split_once(' ').ok_or(Error::Value)?;
                    let gesture = gesture.parse().map_err(|_| Error::Value)?;
                    let operation = Operation::from_name(operation).ok_or(Error::Value)?;
                    self.assign(gesture, operation)?;
                }
                OWN_GESTURE => {
                    let mut words = value.splitn(3, ' ');
                    let mut word = || words.next().ok_or(Error::Value);
                    let (application, gesture, operation) = (word()?, word()?, word()?);
                    let gesture = gesture.parse().map_err(|_| Error::Value)?;
                    let operation = match operation {
                        AS_ELSEWHERE => None,
                        name => Some(Operation::from_name(name).ok_or(Error::Value)?),
                    };
                    self.assign_own(application, gesture, operation)?;
                }
                TITLE => {
                    let (click, operation) = value.split_once(' ').ok_or(Error::Value)?;
                    let click = click.parse().map_err(|_| Error::Value)?;
                    let operation = Operation::from_name(operation).ok_or(Error::Value)?;
                    self.assign_title(click, operation)?;
                }
                KEYBOARD => {
                    let found = KEYBOARDS.iter().find(|(known, _)| *known == value);
                    (_, self.keyboard) = *found.ok_or(Error::Value)?;
                }
                POINTER => {
                    let speed = percent(value)?;
                    if !POINTER_SPEEDS.contains(&speed) {
                        return Err(Error::Value);
                    }
                    self.pointer_speed = speed;
                }
                PRESS => self.press.0 = press_operation(value)?,
                PRESS_TIME => self.press.1 = press_time(value)?,
                LONGER_PRESS => self.longer_press.0 = press_operation(value)?,
                LONGER_PRESS_TIME => self.longer_press.1 = press_time(value)?,
                SHORTCUT => {
                    let (operation, shortcut) = value.split_once(' ').ok_or(Error::Value)?;
                    let operation = Operation::from_name(operation).ok_or(Error::Value)?;
                    let shortcut = match shortcut {
                        NO_SHORTCUT => None,
                        shortcut => Some(shortcut.parse().map_err(|_| Error::Value)?),
                    };
                    self.assign_shortcut(operation, shortcut)?;
                }
                _ if source == Source::File => {}
                _ => return Err(Error::Name),
            }
        }
        if source != Source::Change {
            self.give_way();
        }
        self.engine()?;
        // Deve restare leggibile: file e messaggi hanno la stessa lunghezza massima.
        if self.to_string().len() > MAX_TEXT {
            return Err(Error::Length);
        }
        Ok(self)
    }

    /// Ricerca, launcher e cronologia degli appunti hanno combinazioni che le versioni precedenti lasciavano libere, e
    /// che l'utente può aver già scelto per altro: resta la sua scelta, e l'operazione ne prende un'altra delle proprie,
    /// se è libera.
    fn give_way(&mut self) {
        let chosen: Vec<Interaction> = self.shortcuts.iter().filter_map(|(_, own)| *own).collect();
        for operation in [
            Operation::Search,
            Operation::Launcher,
            Operation::ClipboardHistory,
        ] {
            let is_own = self.shortcuts.iter().any(|(own, _)| *own == operation);
            let initial: Vec<Interaction> = initial_shortcuts(self.preset, operation).collect();
            if !is_own && initial.iter().any(|shortcut| chosen.contains(shortcut)) {
                let free = initial.iter().find(|shortcut| !chosen.contains(shortcut));
                self.shortcuts.push((operation, free.copied()));
            }
        }
    }

    fn assign(&mut self, gesture: Interaction, operation: Operation) -> Result<(), Error> {
        if !Self::swipes().any(|known| known == gesture) {
            return Err(Error::Value);
        }
        self.swipes.retain(|(own, _)| *own != gesture);
        if self.operation(gesture) != operation {
            self.swipes.push((gesture, operation));
        }
        Ok(())
    }

    fn assign_own(
        &mut self,
        application: &str,
        gesture: Interaction,
        operation: Option<Operation>,
    ) -> Result<(), Error> {
        if !Self::swipes().any(|known| known == gesture) {
            return Err(Error::Value);
        }
        self.own_swipes
            .retain(|(name, own, _)| name != application || *own != gesture);
        // Resta anche se altrove il gesto fa lo stesso: lì potrebbe cambiare.
        self.own_swipes
            .extend(operation.map(|operation| (application.into(), gesture, operation)));
        Ok(())
    }

    fn assign_title(&mut self, click: Interaction, operation: Operation) -> Result<(), Error> {
        if !TITLE_CLICKS.contains(&click) || !TITLE_OPERATIONS.contains(&operation) {
            return Err(Error::Value);
        }
        self.titles.retain(|(own, _)| *own != click);
        if initial_title(click) != operation {
            self.titles.push((click, operation));
        }
        Ok(())
    }

    fn assign_shortcut(
        &mut self,
        operation: Operation,
        shortcut: Option<Interaction>,
    ) -> Result<(), Error> {
        let is_initial = initial_shortcut(self.preset, operation) == shortcut;
        if !SHORTCUTS.contains(&operation)
            || !(is_initial || shortcut.is_none_or(Self::is_assignable))
        {
            return Err(Error::Value);
        }
        self.shortcuts.retain(|(own, _)| *own != operation);
        if !is_initial {
            self.shortcuts.push((operation, shortcut));
        }
        Ok(())
    }
}

/// Che cosa fa un clic sul titolo per chi non ha scelto.
fn initial_title(click: Interaction) -> Operation {
    if click == TITLE_CLICKS[0] {
        Operation::MaximizeWindow
    } else {
        Operation::Nothing
    }
}

fn press_operation(value: &str) -> Result<Operation, Error> {
    let operation = Operation::from_name(value);
    let operation = operation.filter(|operation| PRESS_OPERATIONS.contains(operation));
    operation.ok_or(Error::Value)
}

fn press_time(value: &str) -> Result<u32, Error> {
    let time = number(value).map(u32::from);
    time.filter(|time| PRESS_TIMES.contains(time))
        .ok_or(Error::Value)
}

/// Che cosa fa la pressione prolungata in un profilo.
fn initial_press(profile: &Profile) -> (Operation, u32) {
    let scope = Scope::context(Context::Shell);
    let mut times = (1..).zip(profile.thresholds.hold);
    let found = times.find(|(stage, _)| {
        profile.find(&scope, Interaction::Hold(*stage)) == Some(Operation::EditMode)
    });
    let time = profile.thresholds.hold[2];
    found.map_or((Operation::Nothing, time), |(_, time)| {
        (Operation::EditMode, time)
    })
}

/// Scorciatoia che un'operazione ha in un profilo.
fn initial_shortcut(preset: Preset, operation: Operation) -> Option<Interaction> {
    initial_shortcuts(preset, operation).next()
}

/// Tutte, dalla principale.
fn initial_shortcuts(preset: Preset, operation: Operation) -> impl Iterator<Item = Interaction> {
    let bindings = preset.profile().bindings.into_iter();
    bindings
        .filter(move |binding| binding.operation == operation)
        .map(|binding| binding.interaction)
        .filter(|interaction| matches!(interaction, Interaction::Shortcut { .. }))
}

fn switch(value: &str) -> Result<bool, Error> {
    match value {
        "attivo" => Ok(true),
        "spento" => Ok(false),
        _ => Err(Error::Value),
    }
}

fn percent(value: &str) -> Result<u16, Error> {
    value.strip_suffix('%').and_then(number).ok_or(Error::Value)
}

/// Il testo di un file.
impl fmt::Display for Gestures {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let switch = |value| if value { "attivo" } else { "spento" };
        let found = PRESETS.iter().find(|(_, preset)| *preset == self.preset);
        // Ogni profilo ha un nome.
        let preset = found.map_or("", |(name, _)| name);
        writeln!(formatter, "{} = {}", VERSION.0, VERSION.1)?;
        // Per primo: ciò che segue lo modifica.
        writeln!(formatter, "{PRESET} = {preset}")?;
        let scroll = switch(self.natural_scroll);
        writeln!(formatter, "{NATURAL_SCROLL} = {scroll}")?;
        writeln!(formatter, "{DOUBLE_CLICK} = {}", self.double_click)?;
        // Le scelte iniziali che seguono non si scrivono: con ogni scorciatoia cambiata il testo resta entro il limite.
        let (own, initial) = (self.assistance, Assistance::default());
        if own.time_percent != initial.time_percent {
            writeln!(formatter, "{TIME} = {}%", own.time_percent)?;
        }
        if own.movement_percent != initial.movement_percent {
            writeln!(formatter, "{MOVEMENT} = {}%", own.movement_percent)?;
        }
        if own.simple_only != initial.simple_only {
            writeln!(formatter, "{SIMPLE} = {}", switch(own.simple_only))?;
        }
        let keyboard = KEYBOARDS.iter().find(|(_, own)| *own == self.keyboard);
        if let Some((name, _)) = keyboard.filter(|_| self.keyboard != KeyboardLayout::default()) {
            writeln!(formatter, "{KEYBOARD} = {name}")?;
        }
        if self.pointer_speed != POINTER_SPEED {
            writeln!(formatter, "{POINTER} = {}%", self.pointer_speed)?;
        }
        for (gesture, operation) in &self.swipes {
            writeln!(formatter, "{GESTURE} = {gesture} {}", operation.name())?;
        }
        for (application, gesture, operation) in &self.own_swipes {
            let operation = operation.name();
            writeln!(
                formatter,
                "{OWN_GESTURE} = {application} {gesture} {operation}"
            )?;
        }
        for (click, operation) in &self.titles {
            writeln!(formatter, "{TITLE} = {click} {}", operation.name())?;
        }
        let initial = initial_press(&self.preset.profile());
        for (name, time_name, own, initial) in [
            (PRESS, PRESS_TIME, self.press, initial),
            (LONGER_PRESS, LONGER_PRESS_TIME, self.longer_press, LONGER),
        ] {
            if own.0 != initial.0 {
                writeln!(formatter, "{name} = {}", own.0.name())?;
            }
            if own.1 != initial.1 {
                writeln!(formatter, "{time_name} = {}", own.1)?;
            }
        }
        for (operation, shortcut) in &self.shortcuts {
            write!(formatter, "{SHORTCUT} = {} ", operation.name())?;
            match shortcut {
                Some(shortcut) => writeln!(formatter, "{shortcut}")?,
                None => writeln!(formatter, "{NO_SHORTCUT}")?,
            }
        }
        Ok(())
    }
}
