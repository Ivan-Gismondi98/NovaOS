//! Percorso dell'input: dal dispositivo alle regole di NOVA e da queste al desktop.
//!
//! Sostituisce il compositore, che arriva con la Fase 12. Gli eventi e l'orologio si
//! ricevono da fuori, quindi la stessa sequenza dà sempre lo stesso risultato.

use nova_interaction::{
    Button, Context, HOLD_STAGES, Interaction as Gesture, Key, Millis, Modifiers, Operation,
    PointerEvent, PointerRecognizer, Position, Target, Thresholds, TouchEvent, TouchRecognizer,
};
use nova_theme::base;
use nova_ui_core::{
    Command, Frame, Interaction, Key as UiKey, Layer, Node, Point, Rect, Scene, Surface,
    TextMeasurer, TextRole, UiEvent, WidgetId,
};

use crate::arrangement::{Arrangement, Handle, overlaps};
use crate::desktop::{
    DOCK, Desktop, DesktopError, EDIT_DONE, ENTRY, FILES, GRIP, QUICK, SEARCH, SETTINGS, SIDE_DOCK,
    Subject,
};

/// Sotto a questa durata l'indicatore non compare: a ogni clic lampeggerebbe.
const INDICATOR_DELAY: Millis = 250;
const INDICATOR_SIZE: f32 = 52.0;
const INDICATOR_WIDTH: f32 = 4.0;
const HINT: WidgetId = WidgetId::new("suggerimento-pressione");
/// Spostamento con le frecce in Edit Mode.
const STEP: f32 = 8.0;

/// Evento già tradotto dal driver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceEvent {
    PointerMoved(Point),
    ButtonPressed(Button, Point),
    ButtonReleased(Button, Point),
    /// `text` è il carattere prodotto dalla disposizione di tastiera.
    KeyPressed {
        modifiers: Modifiers,
        key: Key,
        text: Option<char>,
    },
    /// Modificatori ora premuti, inviati a ogni cambiamento.
    ModifiersChanged(Modifiers),
    TouchDown(u32, Point),
    TouchMoved(u32, Point),
    TouchUp(u32, Point),
    /// Il dispositivo ha comunicato tutte le dita dello stesso istante.
    TouchFrame,
}

#[derive(Clone, Copy)]
struct Press {
    subject: Subject,
    context: Context,
    origin: Point,
}

pub struct Session {
    pub desktop: Desktop,
    pub interaction: Interaction,
    size: (f32, f32),
    pointer: PointerRecognizer,
    touch: TouchRecognizer,
    thresholds: Thresholds,
    modifiers: Modifiers,
    press: Option<Press>,
    /// Dita appoggiate e gesto in corso, da eseguire quando si conclude.
    fingers: usize,
    gesture: Option<Gesture>,
}

impl Session {
    pub fn new(desktop: Desktop, width: f32, height: f32) -> Self {
        let thresholds = desktop.rules().thresholds();
        Self {
            desktop,
            interaction: Interaction::default(),
            size: (width, height),
            pointer: PointerRecognizer::new(thresholds),
            touch: TouchRecognizer::new(thresholds),
            thresholds,
            modifiers: Modifiers::NONE,
            press: None,
            fingers: 0,
            gesture: None,
        }
    }

    /// Schermata all'istante `now`, con l'indicatore della pressione in corso.
    pub fn frame(&self, measurer: &dyn TextMeasurer, now: Millis) -> Frame {
        let (width, height) = self.size;
        let mut layers = self.desktop.layers(width, height);
        if let Some((center, Some(stage), _)) = self.indicator(now)
            && let Some(press) = self.press
            && let Some(operation) = self.operation(press, Gesture::Hold(stage))
        {
            let label = operation.label();
            let theme = self.desktop.theme();
            let text = measurer.width(label, theme.text(base::TYPE_LABEL));
            let size = text.ceil() + 2.0 * base::SPACE_3 + 1.0;
            let root = Node::column([Node::text(label, TextRole::Label)])
                .padding(base::SPACE_2)
                .surface(Surface::Panel);
            let tall = theme.text(base::TYPE_LABEL).line_height + 2.0 * base::SPACE_2;
            let gap = INDICATOR_SIZE / 2.0 + base::SPACE_2;
            // Sopra al puntatore, dove il dito non lo copre; in alto non c'è posto.
            let y = if center.y > tall + 2.0 * gap {
                center.y - gap - tall
            } else {
                center.y + gap
            };
            let x = (center.x - size / 2.0).min(width - size).max(0.0);
            layers.push(Layer::new(HINT, label, Rect::new(x, y, size, 0.0), root));
        }
        Frame::new(self.desktop.theme(), layers, measurer)
    }

    pub fn scene(&self, measurer: &dyn TextMeasurer, now: Millis) -> Scene {
        let mut scene = self.frame(measurer, now).paint(&self.interaction);
        if let Some((center, _, progress)) = self.indicator(now) {
            let colors = self.desktop.theme().theme.colors;
            let rect = Rect::new(center.x, center.y, 0.0, 0.0).inset(-INDICATOR_SIZE / 2.0);
            for (share, color) in [(1.0, colors.panel), (progress, colors.accent)] {
                scene.commands.push(Command::Ring {
                    rect,
                    share,
                    width: INDICATOR_WIDTH,
                    color,
                });
            }
        }
        scene
    }

    /// Centro, grado raggiunto e avanzamento della pressione prolungata.
    fn indicator(&self, now: Millis) -> Option<(Point, Option<u8>, f32)> {
        let early = now.saturating_sub(INDICATOR_DELAY);
        let started = self
            .pointer
            .hold(early)
            .is_some_and(|hold| hold.progress > 0.0);
        let hold = self.pointer.hold(now).filter(|_| started)?;
        Some((point(hold.position), hold.stage, hold.progress))
    }

    /// Istante in cui chiamare [`Self::tick`]: fino ad allora non accade nulla da solo.
    pub fn deadline(&self) -> Option<Millis> {
        self.pointer.deadline()
    }

    pub fn tick(&mut self, measurer: &dyn TextMeasurer, now: Millis) -> Result<(), DesktopError> {
        let event = self.pointer.tick(now);
        self.pointer_event(measurer, event, now)
    }

    pub fn handle(
        &mut self,
        measurer: &dyn TextMeasurer,
        event: DeviceEvent,
        now: Millis,
    ) -> Result<(), DesktopError> {
        match event {
            DeviceEvent::PointerMoved(point) => self.moved(measurer, point, now),
            DeviceEvent::ButtonPressed(button, point) => self.pressed(measurer, button, point, now),
            DeviceEvent::ButtonReleased(button, point) => {
                self.released(measurer, button, point, now)
            }
            DeviceEvent::KeyPressed {
                modifiers,
                key,
                text,
            } => self.key(measurer, modifiers, key, text, now),
            DeviceEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                Ok(())
            }
            DeviceEvent::TouchDown(id, point) => {
                self.fingers += 1;
                if self.fingers == 1 {
                    // Con un dito solo il tocco vale come il pulsante sinistro.
                    self.pressed(measurer, Button::Left, point, now)?;
                } else {
                    self.cancel_press(measurer, now)?;
                }
                let event = self.touch.down(id, position(point), now);
                self.touch_event(measurer, event, point, now)
            }
            DeviceEvent::TouchMoved(id, point) => {
                if self.fingers == 1 {
                    self.moved(measurer, point, now)?;
                }
                self.touch.moved(id, position(point));
                Ok(())
            }
            DeviceEvent::TouchFrame => {
                let event = self.touch.frame(now);
                self.touch_event(measurer, event, Point { x: 0.0, y: 0.0 }, now)
            }
            DeviceEvent::TouchUp(id, point) => {
                self.fingers = self.fingers.saturating_sub(1);
                if self.fingers == 0 {
                    // Se c'era un secondo dito la pressione è già annullata.
                    self.released(measurer, Button::Left, point, now)?;
                }
                let event = self.touch.up(id, now);
                self.touch_event(measurer, event, point, now)
            }
        }
    }

    fn moved(
        &mut self,
        measurer: &dyn TextMeasurer,
        to: Point,
        now: Millis,
    ) -> Result<(), DesktopError> {
        self.send(measurer, UiEvent::PointerMoved(to), now)?;
        let event = self.pointer.moved(position(to), now);
        self.pointer_event(measurer, event, now)
    }

    fn pressed(
        &mut self,
        measurer: &dyn TextMeasurer,
        button: Button,
        at: Point,
        now: Millis,
    ) -> Result<(), DesktopError> {
        self.refresh_thresholds();
        let frame = self.frame(measurer, now);
        let hit = frame.hit_test(at);
        let blocked = hit.is_none() && frame.is_modal();
        let (subject, context) = self.classify(&frame, at);
        let press = Press {
            subject,
            context,
            origin: at,
        };
        let mut stages = [false; HOLD_STAGES];
        if !frame.is_modal() && !hit.is_some_and(|hit| hit.drags) {
            for (stage, active) in (1..).zip(&mut stages) {
                // Un grado senza effetto non deve far comparire l'indicatore.
                *active = self
                    .operation(press, Gesture::Hold(stage))
                    .is_some_and(|operation| self.desktop.supports(operation, subject));
            }
        }
        // Fuori da un menu qualunque pulsante lo chiude, senza agire su ciò che c'è sotto.
        if button == Button::Left || blocked {
            self.send(measurer, UiEvent::PointerPressed(at), now)?;
        }
        if blocked {
            self.press = None;
            return Ok(());
        }
        self.select_grip(hit.and_then(|hit| hit.widget))?;
        self.press = Some(press);
        let event = self.pointer.press(button, position(at), now, stages);
        self.pointer_event(measurer, event, now)
    }

    fn released(
        &mut self,
        measurer: &dyn TextMeasurer,
        button: Button,
        at: Point,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let event = self.pointer.release(button, position(at), now);
        let press = self.press;
        self.pointer_event(measurer, event, now)?;
        if button == Button::Left {
            // Gli elementi seguono le regole di NOVA, non l'attivazione del toolkit.
            if matches!(press, Some(press) if matches!(press.subject, Subject::Entry(_))) {
                self.interaction_cancel(measurer, now)?;
            } else {
                self.send(measurer, UiEvent::PointerReleased(at), now)?;
            }
        }
        self.press = None;
        Ok(())
    }

    /// Esc o un secondo dito: il rilascio non deve più avere effetto.
    fn cancel_press(
        &mut self,
        measurer: &dyn TextMeasurer,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let event = self.pointer.cancel();
        self.pointer_event(measurer, event, now)?;
        self.interaction_cancel(measurer, now)
    }

    fn interaction_cancel(
        &mut self,
        measurer: &dyn TextMeasurer,
        now: Millis,
    ) -> Result<(), DesktopError> {
        self.send(measurer, UiEvent::PointerCancelled, now)
    }

    fn pointer_event(
        &mut self,
        measurer: &dyn TextMeasurer,
        event: Option<PointerEvent>,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let (Some(event), Some(press)) = (event, self.press) else {
            return Ok(());
        };
        match event {
            PointerEvent::Click {
                button,
                count,
                position,
            } => {
                let gesture = Gesture::Click {
                    button,
                    count,
                    modifiers: self.modifiers,
                };
                let operation = self.operation(press, gesture);
                let common = matches!(operation, None | Some(Operation::Select | Operation::Open));
                // Pulsanti, menu e cursori rispondono da soli al clic normale.
                if common && !self.desktop.supports(Operation::Select, press.subject) {
                    return Ok(());
                }
                if !common {
                    self.interaction_cancel(measurer, now)?;
                }
                self.run(
                    measurer,
                    gesture,
                    operation,
                    press.subject,
                    point(position),
                    now,
                )
            }
            PointerEvent::Hold { stage, position } => {
                self.interaction_cancel(measurer, now)?;
                let gesture = Gesture::Hold(stage);
                let operation = self.operation(press, gesture);
                self.run(
                    measurer,
                    gesture,
                    operation,
                    press.subject,
                    point(position),
                    now,
                )
            }
            PointerEvent::DragStarted { position, .. } => {
                let frame = self.frame(measurer, now);
                let grabbed = self.grip_at(&frame, press.origin).is_some();
                if let Some(editor) = self.desktop.editor_mut()
                    && grabbed
                    && let Some(rect) = frame.rect(editor.selected)
                {
                    editor.grab(press.origin, rect);
                }
                self.drag(measurer, press.origin, point(position), now);
                Ok(())
            }
            PointerEvent::DragMoved(position) => {
                self.drag(measurer, press.origin, point(position), now);
                Ok(())
            }
            PointerEvent::DragEnded(_) => {
                if let Some(editor) = self.desktop.editor_mut() {
                    editor.finish_drag();
                }
                Ok(())
            }
            PointerEvent::DragCancelled => {
                if let Some(editor) = self.desktop.editor_mut() {
                    editor.cancel_drag();
                }
                Ok(())
            }
        }
    }

    fn touch_event(
        &mut self,
        measurer: &dyn TextMeasurer,
        event: Option<TouchEvent>,
        at: Point,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let finished = match event {
            Some(TouchEvent::Tap { fingers, .. }) => Some(Gesture::Tap(fingers)),
            Some(TouchEvent::SwipeStarted {
                fingers, direction, ..
            }) => {
                self.gesture = Some(Gesture::swipe(fingers, direction));
                None
            }
            Some(TouchEvent::PinchStarted { .. }) => {
                self.gesture = Some(Gesture::Pinch);
                None
            }
            Some(TouchEvent::RotateStarted(_)) => {
                self.gesture = Some(Gesture::Rotate);
                None
            }
            Some(TouchEvent::Ended) => self.gesture.take(),
            Some(TouchEvent::Cancelled) => {
                self.gesture = None;
                None
            }
            _ => None,
        };
        let Some(gesture) = finished else {
            return Ok(());
        };
        let frame = self.frame(measurer, now);
        if frame.is_modal() {
            return Ok(());
        }
        let (subject, context) = self.classify(&frame, at);
        let press = Press {
            subject,
            context,
            origin: at,
        };
        let operation = self.operation(press, gesture);
        self.run(measurer, gesture, operation, subject, at, now)
    }

    fn key(
        &mut self,
        measurer: &dyn TextMeasurer,
        modifiers: Modifiers,
        key: Key,
        text: Option<char>,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let frame = self.frame(measurer, now);
        if key == Key::Escape {
            if self.press.take().is_some() {
                if let Some(editor) = self.desktop.editor_mut() {
                    editor.cancel_drag();
                }
                self.pointer.cancel();
                return self.interaction_cancel(measurer, now);
            }
            if !frame.is_modal() && self.desktop.is_selecting() {
                self.desktop.clear_selection();
                return Ok(());
            }
        }
        if self.desktop.editor().is_some()
            && self.edit_key(measurer, &frame, modifiers, key, now)?
        {
            return Ok(());
        }
        let shortcut = Gesture::shortcut(modifiers, key);
        let typed = modifiers == Modifiers::NONE || (modifiers.shift && text.is_some());
        if !typed && !frame.is_modal() {
            let focus = self.interaction.focus().and_then(|id| frame.rect(id));
            let at = focus.map_or(Point { x: 0.0, y: 0.0 }, Rect::center);
            let (subject, context) = match (focus, self.desktop.selected().next()) {
                (Some(_), _) => self.classify(&frame, at),
                (None, Some(entry)) => (Subject::Entry(entry), Context::Item),
                (None, None) => (Subject::Desktop, Context::Desktop),
            };
            let press = Press {
                subject,
                context,
                origin: at,
            };
            if let Some(operation) = self.operation(press, shortcut) {
                return self.run(measurer, shortcut, Some(operation), subject, at, now);
            }
        }
        let Some(key) = ui_key(modifiers, key, text) else {
            return Ok(());
        };
        self.send(measurer, UiEvent::KeyPressed(key), now)?;
        if matches!(key, UiKey::Tab | UiKey::BackTab) {
            self.select_grip(self.interaction.focus())?;
        }
        Ok(())
    }

    /// Frecce e Invio sul componente scelto in Edit Mode. Restituisce `false` se il tasto
    /// spetta al toolkit.
    fn edit_key(
        &mut self,
        measurer: &dyn TextMeasurer,
        frame: &Frame,
        modifiers: Modifiers,
        key: Key,
        now: Millis,
    ) -> Result<bool, DesktopError> {
        let on_grip = self
            .interaction
            .focus()
            .is_some_and(|focus| self.is_grip(focus));
        let offset = match key {
            _ if !on_grip => return Ok(false),
            Key::Enter => {
                self.apply(measurer, nova_ui_core::Action::Activate(EDIT_DONE), now)?;
                return Ok(true);
            }
            Key::Left => Point { x: -STEP, y: 0.0 },
            Key::Right => Point { x: STEP, y: 0.0 },
            Key::Up => Point { x: 0.0, y: -STEP },
            Key::Down => Point { x: 0.0, y: STEP },
            _ => return Ok(false),
        };
        let handle = if modifiers.shift {
            Handle::Right
        } else {
            Handle::Body
        };
        let screen = self.screen(frame);
        let before = *self.desktop.arrangement();
        if let Some(editor) = self.desktop.editor_mut()
            && let Some(rect) = frame.rect(editor.selected)
        {
            let limits = Arrangement::width_limits(rect.width, editor.current());
            editor.shift(handle, rect, limits, offset, screen);
            self.keep_apart(measurer, frame, before, now);
        }
        Ok(true)
    }

    fn drag(&mut self, measurer: &dyn TextMeasurer, origin: Point, to: Point, now: Millis) {
        let frame = self.frame(measurer, now);
        let screen = self.screen(&frame);
        let before = *self.desktop.arrangement();
        let Some(editor) = self.desktop.editor_mut() else {
            return;
        };
        if editor.is_dragging() {
            let offset = Point {
                x: to.x - origin.x,
                y: to.y - origin.y,
            };
            editor.drag(offset, screen);
            self.keep_apart(measurer, &frame, before, now);
        }
    }

    /// Annulla l'ultima modifica se ha portato un componente sopra a un altro.
    fn keep_apart(
        &mut self,
        measurer: &dyn TextMeasurer,
        previous: &Frame,
        before: Arrangement,
        now: Millis,
    ) {
        let count = |frame: &Frame| {
            let components = self.desktop.components();
            let rects: Vec<Rect> = components
                .iter()
                .filter_map(|(id, _)| frame.rect(*id))
                .collect();
            let pairs = rects.iter().enumerate();
            pairs
                .flat_map(|(index, first)| {
                    rects[index + 1..].iter().map(move |other| (first, other))
                })
                .filter(|(first, second)| overlaps(**first, **second))
                .count()
        };
        // Un'altra dimensione del testo può averli già sovrapposti: allora si può spostarli.
        let blocked = count(&self.frame(measurer, now)) > count(previous);
        if blocked {
            if let Some(editor) = self.desktop.editor_mut() {
                editor.arrangement = before;
            }
            self.desktop.notify("Lo spazio è già occupato");
        }
    }

    /// Area disponibile: tutto lo schermo sotto alla barra.
    fn screen(&self, frame: &Frame) -> Rect {
        let top = frame
            .rect(crate::desktop::BAR)
            .map_or(0.0, |bar| bar.bottom());
        Rect::new(0.0, top, self.size.0, self.size.1 - top)
    }

    fn send(
        &mut self,
        measurer: &dyn TextMeasurer,
        event: UiEvent,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let frame = self.frame(measurer, now);
        match self.interaction.handle(&frame, event) {
            Some(action) => self.apply(measurer, action, now),
            None => Ok(()),
        }
    }

    fn apply(
        &mut self,
        measurer: &dyn TextMeasurer,
        action: nova_ui_core::Action,
        now: Millis,
    ) -> Result<(), DesktopError> {
        let editing = self.desktop.editor().is_some();
        let before = *self.desktop.arrangement();
        let previous = editing.then(|| self.frame(measurer, now));
        self.desktop.apply(action)?;
        match previous {
            Some(frame) if self.desktop.editor().is_some() => {
                self.keep_apart(measurer, &frame, before, now);
            }
            _ => self.focus_editor(measurer, now),
        }
        Ok(())
    }

    fn run(
        &mut self,
        measurer: &dyn TextMeasurer,
        gesture: Gesture,
        operation: Option<Operation>,
        subject: Subject,
        at: Point,
        now: Millis,
    ) -> Result<(), DesktopError> {
        self.desktop.recognized(gesture, operation);
        let Some(operation) = operation else {
            return Ok(());
        };
        if operation == Operation::ContextMenu && self.desktop.supports(operation, subject) {
            self.desktop.show_context_menu(at, subject);
        } else {
            self.desktop.perform(operation, subject)?;
        }
        if operation == Operation::Search {
            let frame = self.frame(measurer, now);
            self.interaction.set_focus(&frame, SEARCH);
        }
        self.focus_editor(measurer, now);
        Ok(())
    }

    /// All'apertura di Edit Mode il focus va sul componente da modificare.
    fn focus_editor(&mut self, measurer: &dyn TextMeasurer, now: Millis) {
        let Some(editor) = self.desktop.editor() else {
            return;
        };
        let components = self.desktop.components();
        let index = (0..)
            .zip(components)
            .find_map(|(index, (id, _))| (id == editor.selected).then_some(index));
        if let Some(index) = index {
            let frame = self.frame(measurer, now);
            self.interaction.set_focus(&frame, GRIP.item(index));
        }
    }

    fn operation(&self, press: Press, gesture: Gesture) -> Option<Operation> {
        let target = Target {
            application: None,
            context: Some(press.context),
        };
        let resolution = self.desktop.rules().resolve(target, gesture);
        resolution.map(|resolution| resolution.operation)
    }

    fn is_grip(&self, id: WidgetId) -> bool {
        let count = self.desktop.components().len() as u32;
        (0..count).any(|index| id == GRIP.item(index))
    }

    fn grip_at(&self, frame: &Frame, at: Point) -> Option<WidgetId> {
        frame.hit_test(at)?.widget.filter(|id| self.is_grip(*id))
    }

    fn select_grip(&mut self, id: Option<WidgetId>) -> Result<(), DesktopError> {
        match id.filter(|id| self.desktop.editor().is_some() && self.is_grip(*id)) {
            Some(grip) => self.desktop.apply(nova_ui_core::Action::Activate(grip)),
            None => Ok(()),
        }
    }

    fn classify(&self, frame: &Frame, at: Point) -> (Subject, Context) {
        let Some(hit) = frame.hit_test(at) else {
            return (Subject::Desktop, Context::Desktop);
        };
        let entry = self
            .desktop
            .visible_entries()
            .map(|(index, _)| index)
            .find(|index| hit.widget == Some(ENTRY.item(*index)));
        match (entry, hit.layer) {
            (Some(index), _) => (Subject::Entry(index), Context::Item),
            (None, DOCK | SIDE_DOCK | QUICK) => (Subject::Component(hit.layer), Context::Shell),
            (None, FILES | SETTINGS) => (Subject::Other, Context::Content),
            _ => (Subject::Other, Context::Shell),
        }
    }

    /// Le soglie dipendono dal profilo e dalle regole di accessibilità, che possono cambiare.
    fn refresh_thresholds(&mut self) {
        let thresholds = self.desktop.rules().thresholds();
        if thresholds != self.thresholds {
            self.thresholds = thresholds;
            self.pointer = PointerRecognizer::new(thresholds);
            self.touch = TouchRecognizer::new(thresholds);
        }
    }
}

fn position(point: Point) -> Position {
    Position::new(point.x, point.y)
}

fn point(position: Position) -> Point {
    Point {
        x: position.x,
        y: position.y,
    }
}

fn ui_key(modifiers: Modifiers, key: Key, text: Option<char>) -> Option<UiKey> {
    Some(match key {
        Key::Tab if modifiers.shift => UiKey::BackTab,
        Key::Tab => UiKey::Tab,
        Key::Enter => UiKey::Enter,
        Key::Escape => UiKey::Escape,
        Key::Backspace => UiKey::Backspace,
        Key::Delete => UiKey::Delete,
        Key::Up => UiKey::Up,
        Key::Down => UiKey::Down,
        Key::Left => UiKey::Left,
        Key::Right => UiKey::Right,
        Key::Space => UiKey::Character(' '),
        Key::Character(_) => UiKey::Character(text?),
        Key::Function(_) | Key::Print => return None,
    })
}
