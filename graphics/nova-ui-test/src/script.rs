//! Azioni dell'utente, eseguite subito sull'applicazione e scritte per ripeterle nella macchina virtuale.
//!
//! `tools/nova-dev`, `components.rs`, legge le istruzioni prodotte qui: vanno cambiati insieme.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use nova_display_protocol::{
    Button, Configuration, EventKind, Modifiers, Phase, Point as Position, Scale, Size,
};
use nova_ui::View;
use nova_ui::core::{Point, Rect, WidgetId};

use crate::choices::Choices;
use crate::{OPAQUE, SIZE, Shopping};

pub type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Angolo del contenuto della finestra sullo schermo di prova, in pixel: il servizio grafico la apre al centro.
const ORIGIN: (u32, u32) = (260, 149);
/// Punti di uno scatto della rotellina.
const WHEEL: i32 = 48;
/// Punto dello schermo in cui il puntatore interrompe il servizio grafico.
const FAULT: (u32, u32) = (1279, 0);
const SHIFT: u16 = 0xe1;
const CONTROL: u16 = 0xe0;

/// Tasti che non scrivono: nome per QEMU e codice.
#[derive(Clone, Copy, Debug)]
pub enum Press {
    Tab,
    BackTab,
    Enter,
    Down,
    Right,
    Left,
    Home,
    Delete,
    /// Ctrl con una lettera minuscola.
    Control(char),
}

pub struct Script {
    pub app: Shopping,
    view: View,
    lines: String,
    /// Immagini attese: nome e pixel.
    images: Vec<(String, Vec<u8>)>,
    pointer: Point,
    device: Option<Device>,
    /// Dall'ultima immagine non ci sono state altre azioni.
    has_looked: bool,
    choices: Choices,
    /// L'aspetto è cambiato e non è ancora stato guardato.
    is_restyled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Device {
    Mouse,
    Keyboard,
    Touch,
}

impl Script {
    pub fn new() -> Outcome<Self> {
        let choices = Choices::default();
        let mut ask = choices.ask();
        ask(OPAQUE);
        let app = Shopping::new(ask)?;
        let size = Size::new(SIZE.0, SIZE.1).ok_or("dimensioni della finestra")?;
        let view = View::new(true)?;
        let (x, y) = ORIGIN;
        let mut script = Self {
            app,
            view,
            lines: format!("finestra {x} {y} {} {}\n", SIZE.0, SIZE.1),
            images: Vec::new(),
            pointer: Point::default(),
            device: None,
            has_looked: false,
            choices,
            is_restyled: false,
        };
        script.open(size);
        Ok(script)
    }

    fn open(&mut self, size: Size) {
        self.event(EventKind::Configured(Configuration {
            number: 1,
            size,
            scale: Scale::NORMAL,
        }));
        self.event(EventKind::Focused(true));
    }

    /// Il servizio grafico si interrompe e un altro riapre la finestra al centro.
    pub fn interrupt(&mut self) -> Outcome {
        self.using(Device::Mouse)?;
        let (x, y) = FAULT;
        self.line(format_args!("guasto {x} {y}"));
        self.open(Size::new(SIZE.0, SIZE.1).ok_or("dimensioni della finestra")?);
        Ok(())
    }

    fn event(&mut self, event: EventKind) {
        self.view.handle(&mut self.app, event);
        self.follow();
    }

    /// Fa arrivare all'applicazione l'aspetto che ha chiesto.
    fn follow(&mut self) {
        if let Some(event) = self.choices.answer() {
            self.view.handle(&mut self.app, event);
            self.is_restyled = true;
        }
    }

    /// L'utente ha già scelto questo aspetto.
    pub fn choose(&mut self, text: &str) {
        self.choices.ask()(text);
        self.follow();
        self.is_restyled = false;
    }

    /// Gli eventi di dispositivi diversi possono arrivare in un altro ordine: prima di cambiare dispositivo si
    /// attende l'effetto di quelli già inviati.
    fn using(&mut self, device: Device) -> Outcome {
        let is_other = self
            .device
            .replace(device)
            .is_some_and(|last| last != device);
        if is_other && !self.has_looked {
            self.look(&format!("passaggio-{}", self.images.len()))?;
        }
        // Il nuovo aspetto passa dai servizi: un'azione può arrivare prima, e le misure cambiano.
        if std::mem::take(&mut self.is_restyled) && !self.has_looked {
            self.look(&format!("aspetto-{}", self.images.len()))?;
        }
        self.has_looked = false;
        Ok(())
    }

    fn line(&mut self, text: std::fmt::Arguments<'_>) {
        // Scrivere in una stringa riesce sempre.
        let _ = writeln!(self.lines, "{text}");
    }

    fn on_screen(at: Point) -> (u32, u32) {
        (at.x as u32 + ORIGIN.0, at.y as u32 + ORIGIN.1)
    }

    pub fn rect(&mut self, id: WidgetId) -> Outcome<Rect> {
        let (frame, _) = self.view.state(&self.app).ok_or("schermata assente")?;
        Ok(frame
            .rect(id)
            .ok_or_else(|| format!("componente assente: {id:?}"))?)
    }

    /// Centro di un componente, in punti interi.
    fn center(&mut self, id: WidgetId) -> Outcome<Point> {
        let center = self.rect(id)?.center();
        Ok(Point {
            x: center.x.floor(),
            y: center.y.floor(),
        })
    }

    pub fn focus(&mut self) -> Option<WidgetId> {
        self.view.state(&self.app)?.1.focus()
    }

    pub fn point(&mut self, x: f32, y: f32) -> Outcome {
        self.using(Device::Mouse)?;
        self.pointer = Point { x, y };
        let (left, top) = Self::on_screen(self.pointer);
        self.line(format_args!("punta {left} {top}"));
        self.event(EventKind::PointerMoved {
            position: position(self.pointer),
            time: Duration::ZERO,
        });
        Ok(())
    }

    fn button(&mut self, is_pressed: bool) -> Outcome {
        self.using(Device::Mouse)?;
        self.line(format_args!(
            "{}",
            if is_pressed { "premi" } else { "rilascia" }
        ));
        self.event(EventKind::PointerButton {
            button: Button::Primary,
            is_pressed,
            time: Duration::ZERO,
        });
        Ok(())
    }

    pub fn click(&mut self, id: WidgetId) -> Outcome {
        let at = self.center(id)?;
        self.point(at.x, at.y)?;
        self.button(true)?;
        self.button(false)?;
        Ok(())
    }

    pub fn drag(&mut self, from: Point, to: Point) -> Outcome {
        self.point(from.x, from.y)?;
        self.button(true)?;
        self.point(to.x, to.y)?;
        self.button(false)?;
        Ok(())
    }

    pub fn wheel(&mut self, count: u32) -> Outcome {
        self.using(Device::Mouse)?;
        for _ in 0..count {
            self.line(format_args!("rotella"));
            let amount = Position {
                x: 0,
                y: WHEEL * Position::UNIT,
            };
            self.event(EventKind::Scrolled {
                amount,
                time: Duration::ZERO,
            });
        }
        Ok(())
    }

    fn key(&mut self, code: u16, modifiers: Modifiers) {
        for is_pressed in [true, false] {
            self.event(EventKind::Key {
                code,
                is_pressed,
                is_repeated: false,
                modifiers,
                time: Duration::ZERO,
            });
        }
    }

    pub fn press(&mut self, key: Press) -> Outcome {
        self.using(Device::Keyboard)?;
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let control = Modifiers {
            control: true,
            ..none
        };
        let (names, code, modifiers) = match key {
            Press::Tab => ("tab".into(), 0x2b, none),
            Press::BackTab => ("shift tab".into(), 0x2b, shift),
            Press::Enter => ("ret".into(), 0x28, none),
            Press::Down => ("down".into(), 0x51, none),
            Press::Right => ("right".into(), 0x4f, none),
            Press::Left => ("left".into(), 0x50, none),
            Press::Home => ("home".into(), 0x4a, none),
            Press::Delete => ("delete".into(), 0x4c, none),
            Press::Control(letter) => (format!("ctrl {letter}"), letter_code(letter), control),
        };
        self.line(format_args!("tasti {names}"));
        if modifiers.shift {
            self.key(SHIFT, modifiers);
        }
        if modifiers.control {
            self.key(CONTROL, modifiers);
        }
        self.key(code, modifiers);
        Ok(())
    }

    /// Scrive lettere senza accento.
    pub fn write(&mut self, text: &str) -> Outcome {
        self.using(Device::Keyboard)?;
        for character in text.chars() {
            let letter = character.to_ascii_lowercase();
            let shift = character.is_ascii_uppercase();
            let prefix = if shift { "shift " } else { "" };
            self.line(format_args!("tasti {prefix}{letter}"));
            let modifiers = Modifiers {
                shift,
                ..Modifiers::default()
            };
            self.key(letter_code(letter), modifiers);
            self.event(EventKind::Text(character));
        }
        Ok(())
    }

    /// Sposta il focus con Tab, o con Maiusc+Tab se il componente viene prima.
    pub fn focus_on(&mut self, id: WidgetId, backward: bool) -> Outcome {
        for _ in 0..64 {
            if self.focus() == Some(id) {
                return Ok(());
            }
            self.press(if backward { Press::BackTab } else { Press::Tab })?;
        }
        Err(format!("{id:?} non si raggiunge con la tastiera").into())
    }

    /// Il primo tocco nasconde il puntatore, che quindi lascia la finestra.
    pub fn hide_pointer(&mut self) {
        self.event(EventKind::PointerLeft);
    }

    fn finger(&mut self, phase: Phase, at: Point) -> Outcome {
        self.using(Device::Touch)?;
        let (x, y) = Self::on_screen(at);
        match phase {
            Phase::Down => self.line(format_args!("dito-giu {x} {y}")),
            Phase::Moved => self.line(format_args!("dito {x} {y}")),
            Phase::Up | Phase::Cancelled => self.line(format_args!("dito-su")),
        }
        self.event(EventKind::Touch {
            finger: 1,
            phase,
            position: position(at),
        });
        self.event(EventKind::TouchFrame(Duration::ZERO));
        Ok(())
    }

    pub fn tap(&mut self, id: WidgetId) -> Outcome {
        let at = self.center(id)?;
        self.finger(Phase::Down, at)?;
        self.finger(Phase::Up, at)?;
        Ok(())
    }

    /// Un dito va da un punto all'altro in passi uguali.
    pub fn swipe(&mut self, from: Point, to: Point, steps: u8) -> Outcome {
        self.finger(Phase::Down, from)?;
        for step in 1..=steps {
            let share = f32::from(step) / f32::from(steps);
            let at = Point {
                x: (from.x + (to.x - from.x) * share).round(),
                y: (from.y + (to.y - from.y) * share).round(),
            };
            self.finger(Phase::Moved, at)?;
        }
        self.finger(Phase::Up, to)?;
        Ok(())
    }

    /// Da qui in poi la macchina virtuale deve mostrare questa immagine.
    pub fn look(&mut self, name: &str) -> Outcome {
        self.view.draw(&self.app)?;
        let image = self.view.image().ok_or("immagine assente")?;
        self.images.push((name.into(), image.frame().to_vec()));
        self.line(format_args!("guarda {name}"));
        self.has_looked = true;
        self.is_restyled = false;
        Ok(())
    }

    pub fn images(&self) -> &[(String, Vec<u8>)] {
        &self.images
    }

    /// Scrive istruzioni e immagini: quattro byte per pixel, riga per riga.
    pub fn save(&self, directory: &Path) -> Outcome {
        for (name, pixels) in &self.images {
            std::fs::write(directory.join(format!("{name}.rgba")), pixels)?;
        }
        Ok(std::fs::write(directory.join("azioni.txt"), &self.lines)?)
    }
}

fn letter_code(letter: char) -> u16 {
    0x04 + (u32::from(letter) - u32::from('a')) as u16
}

fn position(at: Point) -> Position {
    let scaled = |value: f32| (value * Position::UNIT as f32) as i32;
    Position {
        x: scaled(at.x),
        y: scaled(at.y),
    }
}
