use nova_interaction::{Button, Interaction, Operation};
use nova_window_manager::{Fill, TitleAction, TitleClicks};

/// Azioni dei clic sulla barra del titolo. `operation` indica quella scelta dall'utente per un clic.
pub fn title_clicks(operation: impl Fn(Interaction) -> Operation) -> TitleClicks {
    let action = |button, count| match operation(Interaction::click(button, count)) {
        Operation::MaximizeWindow => Some(TitleAction::Fill(Fill::Whole)),
        Operation::FullScreen => Some(TitleAction::Fill(Fill::Screen)),
        Operation::TileLeft => Some(TitleAction::Fill(Fill::LeftHalf)),
        Operation::TileRight => Some(TitleAction::Fill(Fill::RightHalf)),
        Operation::MinimizeWindow => Some(TitleAction::Minimize),
        _ => None,
    };
    TitleClicks {
        double: action(Button::Left, 2),
        middle: action(Button::Middle, 1),
        secondary: action(Button::Right, 1),
    }
}
