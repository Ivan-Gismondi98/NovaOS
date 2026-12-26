use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::{Button, Interaction, Operation, Risk};

/// Gradi della pressione prolungata.
pub const HOLD_STAGES: usize = 4;
const MAX_BINDINGS: usize = 512;
const MAX_NAME: usize = 40;

/// Soglie di tempo, in millisecondi, e di movimento, in pixel logici.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub hold: [u32; HOLD_STAGES],
    pub double_click: u32,
    /// Durata massima di un tocco con più dita.
    pub tap: u32,
    /// Attesa per contare le dita appoggiate.
    pub settle: u32,
    /// Spostamento oltre il quale una pressione diventa un trascinamento.
    pub movement: u16,
    pub swipe: u16,
    /// Variazione percentuale della distanza fra le dita.
    pub pinch: u16,
    /// Gradi.
    pub rotation: u16,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            hold: [500, 1000, 3000, 10_000],
            double_click: 500,
            tap: 250,
            settle: 40,
            movement: 6,
            swipe: 48,
            pinch: 15,
            rotation: 15,
        }
    }
}

impl Thresholds {
    /// Nome della prima soglia fuori dai limiti.
    fn problem(&self) -> Option<&'static str> {
        let increasing = self.hold.windows(2).all(|pair| pair[0] < pair[1]);
        let checks = [
            (
                "pressione",
                increasing && self.hold[0] >= 200 && self.hold[HOLD_STAGES - 1] <= 60_000,
            ),
            ("doppio-clic", (100..=3000).contains(&self.double_click)),
            ("tocco", (50..=2000).contains(&self.tap)),
            ("conteggio-dita", self.settle <= 200),
            ("movimento", (1..=64).contains(&self.movement)),
            ("swipe", (8..=400).contains(&self.swipe)),
            ("pinch", (2..=100).contains(&self.pinch)),
            ("rotazione", (2..=90).contains(&self.rotation)),
        ];
        checks
            .iter()
            .find_map(|(name, valid)| (!valid).then_some(*name))
    }
}

/// Tipo di elemento sotto il puntatore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// Dock, pannelli, widget e altre parti della Desktop Shell.
    Shell,
    /// File, cartella o voce di un elenco.
    Item,
    Window,
    Desktop,
    /// Contenuto disegnato da un'applicazione.
    Content,
}

/// Dove vale un'associazione. Senza campi vale ovunque.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    /// Identificatore dell'applicazione, per esempio `org.nova.files`.
    pub application: Option<String>,
    pub context: Option<Context>,
}

impl Scope {
    pub const EVERYWHERE: Self = Self {
        application: None,
        context: None,
    };

    pub const fn context(context: Context) -> Self {
        Self {
            application: None,
            context: Some(context),
        }
    }

    /// Un ambito più specifico ha un valore più alto. L'applicazione conta più del contesto.
    pub(crate) fn precedence(&self) -> u8 {
        2 * u8::from(self.application.is_some()) + u8::from(self.context.is_some())
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.application.as_ref().is_none_or(|id| {
            (1..=64).contains(&id.len())
                && id
                    .bytes()
                    .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-'))
        })
    }

    /// Esiste un punto in cui valgono sia questo ambito sia l'altro.
    fn overlaps(&self, other: &Self) -> bool {
        fn compatible<T: PartialEq>(first: &Option<T>, second: &Option<T>) -> bool {
            first.is_none() || second.is_none() || first == second
        }
        compatible(&self.application, &other.application)
            && compatible(&self.context, &other.context)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub scope: Scope,
    pub interaction: Interaction,
    pub operation: Operation,
}

/// Preferenze di interazione. Contiene solo dati: nessun comando o programma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub thresholds: Thresholds,
    /// Il contenuto segue le dita.
    pub natural_scroll: bool,
    pub bindings: Vec<Binding>,
}

/// Motivo per cui un profilo non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Name,
    Threshold(&'static str),
    TooManyBindings,
    Scope(Interaction),
    Interaction(Interaction),
    Reserved(Interaction),
    /// Due operazioni per la stessa interazione nello stesso ambito.
    Conflict(Interaction),
    /// Un'operazione distruttiva si avvia solo dai menu o da tastiera.
    Destructive(Interaction, Operation),
    /// Scorrimento, zoom e rotazione seguono un movimento.
    NeedsMovement(Interaction, Operation),
    /// Il clic sinistro deve selezionare o aprire, altrimenti il sistema è inutilizzabile.
    PrimaryClick,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name => write!(
                formatter,
                "il nome deve avere da 1 a {MAX_NAME} caratteri visibili"
            ),
            Self::Threshold(name) => write!(formatter, "soglia fuori dai limiti: {name}"),
            Self::TooManyBindings => write!(formatter, "più di {MAX_BINDINGS} associazioni"),
            Self::Scope(interaction) => {
                write!(formatter, "applicazione non valida per {interaction}")
            }
            Self::Interaction(interaction) => {
                write!(formatter, "interazione non ammessa: {interaction}")
            }
            Self::Reserved(interaction) => {
                write!(formatter, "{interaction} è riservata al sistema")
            }
            Self::Conflict(interaction) => {
                write!(formatter, "{interaction} ha più di un'operazione")
            }
            Self::Destructive(interaction, operation) => write!(
                formatter,
                "{} non si può assegnare a {interaction}",
                operation.name()
            ),
            Self::NeedsMovement(interaction, operation) => write!(
                formatter,
                "{} richiede un movimento, non {interaction}",
                operation.name()
            ),
            Self::PrimaryClick => formatter.write_str("il clic sinistro deve selezionare o aprire"),
        }
    }
}

impl core::error::Error for Problem {}

/// Situazione ammessa di cui l'utente va avvisato prima di salvare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// In una parte del sistema vale un'altra operazione, più specifica.
    Hidden(Interaction),
    /// Se un clic apre già, il doppio clic non ha effetto.
    IdleDoubleClick,
    /// L'operazione non ha una scorciatoia né un clic semplice.
    NoAlternative(Operation),
}

/// Associazione diversa fra due profili.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub scope: Scope,
    pub interaction: Interaction,
    pub before: Option<Operation>,
    pub after: Option<Operation>,
}

impl Profile {
    pub fn verify(&self) -> Result<(), Problem> {
        let length = self.name.chars().count();
        if !(1..=MAX_NAME).contains(&length)
            || self.name.trim() != self.name
            || self.name.chars().any(char::is_control)
        {
            return Err(Problem::Name);
        }
        if let Some(name) = self.thresholds.problem() {
            return Err(Problem::Threshold(name));
        }
        if self.bindings.len() > MAX_BINDINGS {
            return Err(Problem::TooManyBindings);
        }
        for (index, binding) in self.bindings.iter().enumerate() {
            let interaction = binding.interaction;
            if !interaction.is_valid() {
                return Err(Problem::Interaction(interaction));
            }
            if !binding.scope.is_valid() {
                return Err(Problem::Scope(interaction));
            }
            if Interaction::RESERVED.contains(&interaction) {
                return Err(Problem::Reserved(interaction));
            }
            let is_shortcut = matches!(interaction, Interaction::Shortcut { .. });
            if binding.operation.risk() == Risk::Destructive && !is_shortcut {
                return Err(Problem::Destructive(interaction, binding.operation));
            }
            let moves = matches!(
                interaction,
                Interaction::Swipe { .. } | Interaction::Pinch | Interaction::Rotate
            );
            if binding.operation.is_continuous() && !moves {
                return Err(Problem::NeedsMovement(interaction, binding.operation));
            }
            let repeated = self.bindings[..index]
                .iter()
                .any(|other| other.interaction == interaction && other.scope == binding.scope);
            if repeated {
                return Err(Problem::Conflict(interaction));
            }
        }
        let primary = Interaction::click(Button::Left, 1);
        let usable = |operation| matches!(operation, Operation::Select | Operation::Open);
        let mut clicks = self
            .bindings
            .iter()
            .filter(|binding| binding.interaction == primary);
        let everywhere = self.find(&Scope::EVERYWHERE, primary);
        if everywhere.is_none() || !clicks.all(|binding| usable(binding.operation)) {
            return Err(Problem::PrimaryClick);
        }
        Ok(())
    }

    pub fn warnings(&self) -> Vec<Warning> {
        let mut warnings = Vec::new();
        let mut add = |warning| {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        };
        for binding in &self.bindings {
            let hidden = self.bindings.iter().any(|other| {
                other.interaction == binding.interaction
                    && other.scope.precedence() > binding.scope.precedence()
                    && other.scope.overlaps(&binding.scope)
            });
            if hidden {
                add(Warning::Hidden(binding.interaction));
            }
        }
        let click = |count| self.find(&Scope::EVERYWHERE, Interaction::click(Button::Left, count));
        if click(1) == Some(Operation::Open) && click(2).is_some() {
            add(Warning::IdleDoubleClick);
        }
        for binding in &self.bindings {
            let operation = binding.operation;
            // Per scorrimento, zoom e rotazione ogni applicazione ha comandi propri.
            let covered = operation == Operation::Nothing
                || operation.is_continuous()
                || self
                    .bindings
                    .iter()
                    .any(|other| other.operation == operation && !other.interaction.is_complex());
            if !covered {
                add(Warning::NoAlternative(operation));
            }
        }
        warnings
    }

    /// Operazione definita esattamente in questo ambito.
    pub fn find(&self, scope: &Scope, interaction: Interaction) -> Option<Operation> {
        self.bindings
            .iter()
            .find(|binding| binding.interaction == interaction && binding.scope == *scope)
            .map(|binding| binding.operation)
    }

    /// Sostituisce o aggiunge un'associazione. Con `None` la toglie.
    pub fn assign(&mut self, scope: Scope, interaction: Interaction, operation: Option<Operation>) {
        let position = self
            .bindings
            .iter()
            .position(|binding| binding.interaction == interaction && binding.scope == scope);
        match (position, operation) {
            (Some(index), Some(operation)) => self.bindings[index].operation = operation,
            (Some(index), None) => {
                self.bindings.remove(index);
            }
            (None, Some(operation)) => self.bindings.push(Binding {
                scope,
                interaction,
                operation,
            }),
            (None, None) => {}
        }
    }

    /// Che cosa cambia passando da questo profilo a `next`. Le soglie si confrontano a parte.
    pub fn differences(&self, next: &Self) -> Vec<Difference> {
        let removed = self
            .bindings
            .iter()
            .filter(|binding| next.find(&binding.scope, binding.interaction).is_none())
            .map(|binding| (binding, Some(binding.operation), None));
        let changed = next.bindings.iter().filter_map(|binding| {
            let before = self.find(&binding.scope, binding.interaction);
            (before != Some(binding.operation)).then_some((
                binding,
                before,
                Some(binding.operation),
            ))
        });
        removed
            .chain(changed)
            .map(|(binding, before, after)| Difference {
                scope: binding.scope.clone(),
                interaction: binding.interaction,
                before,
                after,
            })
            .collect()
    }
}
