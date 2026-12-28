//! Azioni dell'utente sulla pagina.

use nova_engine_protocol::{Button, Command, Key, Modifiers as Held, Point};
use servo::{
    ClipboardAction, Code, DevicePoint, InputEvent, Key as PageKey, KeyState, KeyboardEvent,
    Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent,
    MouseMoveEvent, NamedKey, WebView, WheelDelta, WheelEvent, WheelMode,
};

use crate::page::Page;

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

fn modifiers(held: Held) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::SHIFT, held.shift);
    modifiers.set(Modifiers::CONTROL, held.control);
    modifiers.set(Modifiers::ALT, held.alt);
    modifiers
}

/// La pagina riceve il testo solo mentre gestisce questa azione.
pub(crate) fn paste(text: String, view: &WebView, page: &Page) {
    let event = view.notify_input_event(InputEvent::EditingAction(ClipboardAction::Paste));
    page.offer(event, text);
}

/// Consegna l'azione a Servo. Gli altri comandi non arrivano qui.
pub(crate) fn forward(command: &Command, view: &WebView) {
    let press = |action, which, point| {
        let event = MouseButtonEvent::new(action, button(which), place(point).into());
        InputEvent::MouseButton(event)
    };
    let write = |state, pressed, held| {
        InputEvent::Keyboard(KeyboardEvent::new_without_event(
            state,
            key(pressed),
            Code::Unidentified,
            Location::Standard,
            modifiers(held),
            false,
            false,
        ))
    };
    let event = match *command {
        Command::Move(point) => InputEvent::MouseMove(MouseMoveEvent::new(place(point).into())),
        Command::Leave => InputEvent::MouseLeftViewport(MouseLeftViewportEvent {
            focus_moving_to_another_iframe: false,
        }),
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
        Command::KeyDown(pressed, held) => write(KeyState::Down, pressed, held),
        Command::KeyUp(pressed, held) => write(KeyState::Up, pressed, held),
        Command::Copy => InputEvent::EditingAction(ClipboardAction::Copy),
        Command::Cut => InputEvent::EditingAction(ClipboardAction::Cut),
        _ => return,
    };
    view.notify_input_event(event);
}
