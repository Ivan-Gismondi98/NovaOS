//! Come un utente vuole usare mouse, tasti e gesti.

use alloc::vec::Vec;
use core::fmt;

use nova_interaction::{
    Assistance, Context, Direction, Engine, Interaction, Operation, Preset, Scope,
};

use crate::text::{VERSION, lines, number};
use crate::{Error, MAX_TEXT};

const PRESET: &str = "profilo";
const NATURAL_SCROLL: &str = "scorrimento-naturale";
const DOUBLE_CLICK: &str = "doppio-clic";
const TIME: &str = "durate";
const MOVEMENT: &str = "movimento";
const SIMPLE: &str = "solo-gesti-semplici";
const GESTURE: &str = "gesto";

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

/// Un profilo del sistema, con ciò che l'utente ha cambiato. È sempre utilizzabile: chi lo modifica passa da
/// [`Self::changed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gestures {
    preset: Preset,
    natural_scroll: bool,
    /// Millisecondi tra i due clic.
    double_click: u32,
    assistance: Assistance,
    /// Solo quelli diversi dal profilo.
    swipes: Vec<(Interaction, Operation)>,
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
            swipes: Vec::new(),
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

    /// Millisecondi di pressione dopo i quali un componente della scrivania esegue questa operazione. `None` se il
    /// profilo non lo prevede.
    #[must_use]
    pub fn hold(&self, operation: Operation) -> Option<u32> {
        let profile = self.preset.profile();
        let scope = Scope::context(Context::Shell);
        let times = (1..).zip(profile.thresholds.hold);
        let mut found = times.filter(|(stage, _)| {
            profile.find(&scope, Interaction::Hold(*stage)) == Some(operation)
        });
        found
            .next()
            .map(|(_, time)| time * u32::from(self.assistance.time_percent) / 100)
    }

    /// Vero se l'utente ha cambiato qualcosa del profilo.
    #[must_use]
    pub fn is_customized(&self) -> bool {
        *self != Self::new(self.preset)
    }

    /// Le regole da applicare.
    pub fn engine(&self) -> Result<Engine, Error> {
        let mut profile = self.preset.profile();
        profile.natural_scroll = self.natural_scroll;
        profile.thresholds.double_click = self.double_click;
        for (gesture, operation) in &self.swipes {
            profile.assign(Scope::EVERYWHERE, *gesture, Some(*operation));
        }
        Engine::new(profile, self.assistance).map_err(|_| Error::Value)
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
        Self::default().apply(lines, true)
    }

    /// Applica alcune scelte, tutte o nessuna. Il testo non indica la versione. Un profilo nuovo toglie le modifiche
    /// al precedente, ma non le scelte di accessibilità.
    pub fn changed(&self, text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        self.clone().apply(lines(text), false)
    }

    fn apply<'a>(
        mut self,
        lines: impl Iterator<Item = Result<(&'a str, &'a str), Error>>,
        skips_unknown: bool,
    ) -> Result<Self, Error> {
        let mut seen = Vec::new();
        for line in lines {
            let (name, value) = line?;
            // Un gesto può comparire più volte, con operazioni di gesti diversi.
            let key = if name == GESTURE {
                value.split_once(' ').map_or(value, |(gesture, _)| gesture)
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
                    self = Self {
                        assistance: self.assistance,
                        ..Self::new(*preset)
                    };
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
                _ if skips_unknown => {}
                _ => return Err(Error::Name),
            }
        }
        self.engine()?;
        Ok(self)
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
        writeln!(formatter, "{TIME} = {}%", self.assistance.time_percent)?;
        let movement = self.assistance.movement_percent;
        writeln!(formatter, "{MOVEMENT} = {movement}%")?;
        let simple = switch(self.assistance.simple_only);
        writeln!(formatter, "{SIMPLE} = {simple}")?;
        for (gesture, operation) in &self.swipes {
            writeln!(formatter, "{GESTURE} = {gesture} {}", operation.name())?;
        }
        Ok(())
    }
}
