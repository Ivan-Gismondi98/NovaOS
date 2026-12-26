use crate::{
    Button, Context, HOLD_STAGES, Interaction, Operation, Problem, Profile, Risk, Thresholds,
};

/// Regole di accessibilità: valgono con qualunque profilo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assistance {
    /// Moltiplica durate e intervalli, dal 100% al 500%.
    pub time_percent: u16,
    /// Moltiplica il movimento tollerato durante una pressione, dal 100% al 500%.
    pub movement_percent: u16,
    /// Ignora pressioni prolungate e gesti con tre o più dita, pinch e rotazione.
    pub simple_only: bool,
}

impl Default for Assistance {
    fn default() -> Self {
        Self {
            time_percent: 100,
            movement_percent: 100,
            simple_only: false,
        }
    }
}

/// Elemento che riceve l'interazione.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target<'a> {
    pub application: Option<&'a str>,
    pub context: Option<Context>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub operation: Operation,
    pub confirm: bool,
}

/// Profilo attivo, già verificato, con le regole di accessibilità.
#[derive(Clone, Debug)]
pub struct Engine {
    profile: Profile,
    assistance: Assistance,
}

impl Engine {
    pub fn new(profile: Profile, assistance: Assistance) -> Result<Self, Problem> {
        profile.verify()?;
        let limits = 100..=500;
        if !limits.contains(&assistance.time_percent)
            || !limits.contains(&assistance.movement_percent)
        {
            return Err(Problem::Threshold("accessibilità"));
        }
        Ok(Self {
            profile,
            assistance,
        })
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn assistance(&self) -> Assistance {
        self.assistance
    }

    /// Soglie da passare ai riconoscitori.
    pub fn thresholds(&self) -> Thresholds {
        let base = self.profile.thresholds;
        let time = |value: u32| value * u32::from(self.assistance.time_percent) / 100;
        let movement = u32::from(base.movement) * u32::from(self.assistance.movement_percent) / 100;
        Thresholds {
            hold: base.hold.map(time),
            double_click: time(base.double_click),
            tap: time(base.tap),
            movement: u16::try_from(movement).unwrap_or(u16::MAX),
            ..base
        }
    }

    /// Operazione da eseguire, se l'interazione ne ha una.
    pub fn resolve(&self, target: Target<'_>, interaction: Interaction) -> Option<Resolution> {
        if self.assistance.simple_only && interaction.is_complex() {
            return None;
        }
        let operation = self.lookup(target, interaction)?;
        // Il primo clic ha già aperto: il secondo cadrebbe su ciò che si è aperto.
        if let Interaction::Click {
            button: Button::Left,
            count,
            ..
        } = interaction
            && count > 1
            && self.lookup(target, Interaction::click(Button::Left, 1)) == Some(Operation::Open)
        {
            return None;
        }
        (operation != Operation::Nothing).then_some(Resolution {
            operation,
            confirm: matches!(operation.risk(), Risk::Sensitive | Risk::Destructive),
        })
    }

    /// Gradi della pressione prolungata che hanno un effetto su questo elemento.
    pub fn hold_stages(&self, target: Target<'_>) -> [bool; HOLD_STAGES] {
        let mut stages = [false; HOLD_STAGES];
        for (stage, active) in (1..).zip(&mut stages) {
            *active = self.resolve(target, Interaction::Hold(stage)).is_some();
        }
        stages
    }

    /// Fra le associazioni valide per l'elemento prevale la più specifica.
    fn lookup(&self, target: Target<'_>, interaction: Interaction) -> Option<Operation> {
        self.profile
            .bindings
            .iter()
            .filter(|binding| {
                let scope = &binding.scope;
                binding.interaction == interaction
                    && (scope.application.is_none()
                        || scope.application.as_deref() == target.application)
                    && (scope.context.is_none() || scope.context == target.context)
            })
            .max_by_key(|binding| binding.scope.precedence())
            .map(|binding| binding.operation)
    }
}
