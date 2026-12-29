use alloc::vec::Vec;

use crate::{
    Binding, Button, Context, Direction, Interaction, Key, Modifiers, Operation, Profile, Scope,
    Thresholds,
};

/// Profili forniti dal sistema: si duplicano, ma non si modificano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Standard,
    /// Nome di lavoro: prima della distribuzione ne serve uno originale (REV17, I-01).
    MacosLike,
    Touch,
    Minimal,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Standard, Self::MacosLike, Self::Touch, Self::Minimal];

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::MacosLike => "macOS-like",
            Self::Touch => "Touch",
            Self::Minimal => "Minimal",
        }
    }

    pub fn profile(self) -> Profile {
        let mut profile = Profile {
            name: self.name().into(),
            thresholds: Thresholds::default(),
            natural_scroll: matches!(self, Self::MacosLike | Self::Touch),
            bindings: clicks_and_keys(),
        };
        let mut assign = |scope, interaction, operation| {
            profile.assign(scope, interaction, Some(operation));
        };
        if self != Self::Minimal {
            for (scope, stage, operation) in [
                (Scope::EVERYWHERE, 1, Operation::Preview),
                (Scope::EVERYWHERE, 2, Operation::ContextMenu),
                (Scope::context(Context::Shell), 3, Operation::EditMode),
                (Scope::context(Context::Item), 3, Operation::SelectMany),
            ] {
                assign(scope, Interaction::Hold(stage), operation);
            }
            assign(Scope::EVERYWHERE, Interaction::Pinch, Operation::Zoom);
            assign(
                Scope::context(Context::Content),
                Interaction::Rotate,
                Operation::Rotate,
            );
            // In macOS la panoramica e i desktop usano lo stesso numero di dita.
            let desktop_fingers = if self == Self::MacosLike { 4 } else { 3 };
            for (fingers, direction, operation) in [
                (desktop_fingers, Direction::Left, Operation::NextDesktop),
                (
                    desktop_fingers,
                    Direction::Right,
                    Operation::PreviousDesktop,
                ),
                (4, Direction::Up, Operation::WindowOverview),
                (4, Direction::Down, Operation::ApplicationWindows),
            ] {
                assign(
                    Scope::EVERYWHERE,
                    Interaction::swipe(fingers, direction),
                    operation,
                );
            }
        }
        match self {
            Self::MacosLike => {
                let control = Modifiers {
                    control: true,
                    ..Modifiers::NONE
                };
                let click = Interaction::Click {
                    button: Button::Left,
                    count: 1,
                    modifiers: control,
                };
                assign(Scope::EVERYWHERE, click, Operation::ContextMenu);
            }
            Self::Touch => {
                let click = Interaction::click(Button::Left, 1);
                assign(Scope::EVERYWHERE, click, Operation::Open);
                let double = Interaction::click(Button::Left, 2);
                profile.assign(Scope::EVERYWHERE, double, None);
            }
            Self::Standard | Self::Minimal => {}
        }
        profile
    }
}

/// Associazioni comuni a tutti i profili: bastano da sole per usare il sistema.
fn clicks_and_keys() -> Vec<Binding> {
    let modifiers = |control, alt, shift, system| Modifiers {
        control,
        alt,
        shift,
        system,
    };
    let system = Modifiers::SYSTEM;
    let system_shift = modifiers(false, false, true, true);
    let control_system = modifiers(true, false, false, true);
    let control_alt = modifiers(true, true, false, false);
    let alt = modifiers(false, true, false, false);
    let shift = modifiers(false, false, true, false);
    let clicks = [
        (Button::Left, 1, Operation::Select),
        (Button::Left, 2, Operation::Open),
        (Button::Right, 1, Operation::ContextMenu),
        (Button::Back, 1, Operation::Back),
        (Button::Forward, 1, Operation::Forward),
    ]
    .map(|(button, count, operation)| (Interaction::click(button, count), operation));
    let scrolls = [
        Direction::Up,
        Direction::Down,
        Direction::Left,
        Direction::Right,
    ]
    .map(|direction| (Interaction::swipe(2, direction), Operation::Scroll));
    let keys = [
        (Modifiers::NONE, Key::Print, Operation::Screenshot),
        // La prima è quella che si mostra.
        (system, Key::Character('f'), Operation::Search),
        (system, Key::Space, Operation::Search),
        // In una finestra di Windows le due precedenti restano a Windows.
        (control_alt, Key::Character('r'), Operation::Search),
        (system, Key::Character('v'), Operation::ClipboardHistory),
        // Come sopra: anche questa resta a Windows.
        (
            control_alt,
            Key::Character('v'),
            Operation::ClipboardHistory,
        ),
        (system_shift, Key::Space, Operation::Launcher),
        (system, Key::Character('b'), Operation::TopBar),
        (system, Key::Character('t'), Operation::Dock),
        (system, Key::Character('i'), Operation::Settings),
        (system, Key::Character('n'), Operation::Notifications),
        (system, Key::Character('a'), Operation::QuickControls),
        (system, Key::Character('d'), Operation::ShowDesktop),
        (system, Key::Character('p'), Operation::Preview),
        (system, Key::Character('s'), Operation::SelectMany),
        (system, Key::Character('e'), Operation::EditMode),
        (system, Key::Character('l'), Operation::LockScreen),
        (system, Key::Tab, Operation::WindowOverview),
        (system_shift, Key::Tab, Operation::ApplicationWindows),
        (control_system, Key::Left, Operation::PreviousDesktop),
        (control_system, Key::Right, Operation::NextDesktop),
        (system, Key::Up, Operation::MaximizeWindow),
        (Modifiers::NONE, Key::Function(11), Operation::FullScreen),
        (system, Key::Left, Operation::TileLeft),
        (system, Key::Right, Operation::TileRight),
        (system, Key::Down, Operation::MinimizeWindow),
        (alt, Key::Function(4), Operation::CloseWindow),
        (alt, Key::Tab, Operation::NextWindow),
        (alt, Key::Function(7), Operation::MoveWindow),
        (alt, Key::Function(8), Operation::ResizeWindow),
        (alt, Key::Left, Operation::Back),
        (alt, Key::Right, Operation::Forward),
        (shift, Key::Function(10), Operation::ContextMenu),
    ]
    .map(|(modifiers, key, operation)| (Interaction::shortcut(modifiers, key), operation));
    clicks
        .into_iter()
        .chain(scrolls)
        .chain(keys)
        .map(|(interaction, operation)| Binding {
            scope: Scope::EVERYWHERE,
            interaction,
            operation,
        })
        .collect()
}
