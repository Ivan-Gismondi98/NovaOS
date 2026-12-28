//! Azioni dell'utente sulla pagina.

use nova_engine_protocol::{Button, Command, Key, Point};
use servo::{
    DevicePoint, InputEvent, Key as PageKey, KeyState, KeyboardEvent, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NamedKey, WebView, WheelDelta, WheelEvent,
    WheelMode,
};

fn place(point: Point) -> DevicePoint {
    DevicePoint::new(point.x.into(), point.y.into())
}

fn button(button: Button) -> MouseButton {
    match button {
        Button::Primary => MouseButton::Primary,
        Button::Secondary => MouseButton::Secondary,
        Button::Middle => MouseButton::Auxiliary,
    }
}

fn key(key: Key) -> PageKey {
    PageKey::Named(match key {
        Key::Character(letter) => return PageKey::Character(letter.into()),
        Key::Enter => NamedKey::Enter,
        Key::Tab => NamedKey::Tab,
        Key::Backspace => NamedKey::Backspace,
        Key::Delete => NamedKey::Delete,
        Key::Escape => NamedKey::Escape,
        Key::Left => NamedKey::ArrowLeft,
        Key::Right => NamedKey::ArrowRight,
        Key::Up => NamedKey::ArrowUp,
        Key::Down => NamedKey::ArrowDown,
        Key::Home => NamedKey::Home,
        Key::End => NamedKey::End,
        Key::PageUp => NamedKey::PageUp,
        Key::PageDown => NamedKey::PageDown,
    })
}

/// Consegna l'azione a Servo. Gli altri comandi non arrivano qui.
pub(crate) fn forward(command: &Command, view: &WebView) {
    let press = |action, which, point| {
        let event = MouseButtonEvent::new(action, button(which), place(point).into());
        InputEvent::MouseButton(event)
    };
    let write = |state, pressed| {
        InputEvent::Keyboard(KeyboardEvent::from_state_and_key(state, key(pressed)))
    };
    let event = match *command {
        Command::Move(point) => InputEvent::MouseMove(MouseMoveEvent::new(place(point).into())),
        Command::Press(which, point) => press(MouseButtonAction::Down, which, point),
        Command::Release(which, point) => press(MouseButtonAction::Up, which, point),
        Command::Scroll(point, distance) => {
            let delta = WheelDelta {
                x: distance.x.into(),
                y: distance.y.into(),
                z: 0.0,
                mode: WheelMode::DeltaPixel,
            };
            let event = WheelEvent::new(delta, place(point).into(), Modifiers::default());
            InputEvent::Wheel(event)
        }
        Command::KeyDown(pressed) => write(KeyState::Down, pressed),
        Command::KeyUp(pressed) => write(KeyState::Up, pressed),
        _ => return,
    };
    view.notify_input_event(event);
}
