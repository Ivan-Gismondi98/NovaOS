//! Una finestra usata come farebbe una persona, sopra a un motore qualsiasi.

#![allow(dead_code, reason = "ogni prova ne usa una parte")]

use std::time::Duration;

use nova_browser::{Browser, Start};
use nova_display_protocol::{
    Button, Configuration, EventKind, Modifiers, Point, Scale, ScreenInfo, Size, TransparencyCost,
};
use nova_ui::core::{Role, SemanticNode, WidgetId};
use nova_ui::{Application as _, View};

pub(crate) const SCREEN: (u32, u32) = (1280, 800);

pub(crate) struct Window {
    pub(crate) browser: Browser,
    pub(crate) view: View,
    /// In pixel.
    pub(crate) size: (u32, u32),
}

impl Window {
    pub(crate) fn new(start: Start) -> Self {
        let mut window = Self {
            browser: Browser::new(start),
            view: View::new(true).unwrap(),
            size: (0, 0),
        };
        window.resize(1000, 680, 100);
        let screen = ScreenInfo {
            index: 0,
            size: Size::new(SCREEN.0, SCREEN.1).unwrap(),
            refresh: 0,
            scale: Scale::new(100).unwrap(),
        };
        let cost = TransparencyCost {
            without: Duration::ZERO,
            with: Duration::ZERO,
            limit: Duration::ZERO,
        };
        window.browser.screens_changed(&[screen], cost);
        window.send(EventKind::Focused(true));
        window
    }

    pub(crate) fn keep_choices(&mut self, file: &std::path::Path) {
        let start: Start = Box::new(|_, _| Err(std::io::ErrorKind::Other.into()));
        let browser = std::mem::replace(&mut self.browser, Browser::new(start));
        self.browser = browser.with_choices(file.into());
        self.view.invalidate();
    }

    /// Scorre un elenco finché il componente si vede tutto.
    pub(crate) fn reach(&mut self, list: WidgetId, id: WidgetId) {
        let area = self.find(list).unwrap().bounds;
        for step in 0..50 {
            self.browser
                .act(nova_ui::core::Action::Scroll(list, step as f32 * 40.0));
            self.view.invalidate();
            self.settle();
            let bounds = self.find(id).map(|node| node.bounds);
            if bounds.is_some_and(|bounds| bounds.y >= area.y && bounds.bottom() <= area.bottom()) {
                return;
            }
        }
        panic!("{id:?} non si raggiunge");
    }

    /// Dimensioni in punti.
    pub(crate) fn resize(&mut self, width: u32, height: u32, scale: u16) {
        let pixels = |length| length * u32::from(scale) / 100;
        self.size = (pixels(width), pixels(height));
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(scale).unwrap(),
        }));
    }

    pub(crate) fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.browser, event);
        self.settle();
    }

    /// Legge ciò che il motore ha già detto.
    pub(crate) fn settle(&mut self) {
        loop {
            self.view.settle(&mut self.browser);
            let has_worked = self.browser.work();
            self.view.invalidate();
            if !has_worked {
                break;
            }
        }
        let problems = self.view.state(&self.browser).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    pub(crate) fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.browser)
    }

    pub(crate) fn find(&mut self, id: WidgetId) -> Option<SemanticNode> {
        self.nodes().into_iter().find(|node| node.id == Some(id))
    }

    pub(crate) fn has(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.name.contains(text))
    }

    pub(crate) fn address(&mut self) -> String {
        let field = self.find(nova_browser::ADDRESS).unwrap();
        assert_eq!(field.role, Role::TextField);
        field.value.unwrap_or_default()
    }

    /// In punti.
    pub(crate) fn move_to(&mut self, x: f32, y: f32) {
        let unit = Point::UNIT as f32;
        self.send(EventKind::PointerMoved {
            time: Duration::ZERO,
            position: Point {
                x: (x * unit) as i32,
                y: (y * unit) as i32,
            },
        });
    }

    pub(crate) fn click_at(&mut self, x: f32, y: f32) {
        self.move_to(x, y);
        for is_pressed in [true, false] {
            self.send(EventKind::PointerButton {
                time: Duration::ZERO,
                button: Button::Primary,
                is_pressed,
            });
        }
    }

    pub(crate) fn click(&mut self, id: WidgetId) {
        let node = self.find(id).unwrap_or_else(|| panic!("{id:?} assente"));
        assert!(!node.disabled, "{} disattivato", node.name);
        let center = node.bounds.center();
        self.click_at(center.x, center.y);
    }

    pub(crate) fn key(&mut self, code: u16, modifiers: Modifiers) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                code,
                is_pressed,
                is_repeated: false,
                modifiers,
                time: Duration::ZERO,
            });
        }
    }

    pub(crate) fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.send(EventKind::Text(letter));
        }
    }

    /// Scrive nella barra e conferma.
    pub(crate) fn visit(&mut self, address: &str) {
        const L: u16 = 0x0f;
        const ENTER: u16 = 0x28;
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        self.key(L, control);
        self.write(address);
        self.key(ENTER, Modifiers::default());
    }
}
