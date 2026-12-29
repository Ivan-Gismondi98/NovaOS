//! Anteprime già calcolate. Mentre compaiono si ridisegnano a ogni immagine, e ognuna legge milioni di punti.

use alloc::vec::Vec;

use nova_window_manager::Content;

use crate::Zone;
use crate::blend::PIXEL;

/// Byte di tutte le anteprime di uno schermo. Oltre, le altre si calcolano ogni volta.
const LIMIT: usize = 16 << 20;

/// Da che cosa dipende un'anteprima, oltre ai pixel della finestra.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Origin {
    pub(crate) source: Content,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) samples: i32,
}

impl Origin {
    /// Cambia l'immagine del programma, non la memoria: le differenze sono nelle zone cambiate.
    fn is_like(&self, other: &Self) -> bool {
        let source = Content {
            image: other.source.image,
            ..self.source
        };
        Self { source, ..*self } == *other
    }

    fn row(&self) -> usize {
        self.width.max(0) as usize * PIXEL
    }

    pub(crate) fn length(&self) -> usize {
        self.row() * self.height.max(0) as usize
    }
}

/// Pixel di un'anteprima, prima di angoli e trasparenza. Ogni riga si calcola quando serve.
pub(crate) struct Thumbnail {
    origin: Origin,
    pixels: Vec<u8>,
    is_ready: Vec<bool>,
}

impl Thumbnail {
    /// `None` se con quelle che occupano già `used` byte sarebbe troppo grande, o se manca la memoria.
    pub(crate) fn new(origin: Origin, used: usize) -> Option<Self> {
        let length = origin.length();
        if used + length > LIMIT {
            return None;
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(length).ok()?;
        pixels.resize(length, 0);
        Some(Self {
            origin,
            pixels,
            is_ready: alloc::vec![false; origin.height.max(0) as usize],
        })
    }

    /// Falso se non si può riusare.
    pub(crate) fn follow(&mut self, origin: Origin) -> bool {
        let is_like = self.origin.is_like(&origin);
        self.origin = origin;
        is_like
    }

    pub(crate) fn length(&self) -> usize {
        self.pixels.len()
    }

    /// La finestra è cambiata in questa zona, rispetto all'anteprima.
    pub(crate) fn forget(&mut self, zone: Zone) {
        let end = self.is_ready.len();
        let row = |y: i32| (y.max(0) as usize).min(end);
        self.is_ready[row(zone.top)..row(zone.bottom)].fill(false);
    }

    /// Pixel della riga `y`, che `read` calcola la prima volta.
    pub(crate) fn row(&mut self, y: i32, read: impl FnOnce(&mut [u8])) -> &[u8] {
        let (index, length) = (y as usize, self.origin.row());
        let row = &mut self.pixels[index * length..][..length];
        if !core::mem::replace(&mut self.is_ready[index], true) {
            read(row);
        }
        row
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "nelle prove un errore deve interrompere"
    )]

    use nova_display_protocol::control::Program;
    use nova_display_protocol::{EventKind, Image, Layout, Request, Scale, Size, Title, WindowId};
    use nova_theme::{MinuteOfDay, Preferences, themes};
    use nova_window_manager::{Bounds, MemoryId, Screen, WindowManager};

    use super::*;

    /// Le memorie di due finestre.
    fn memories() -> [MemoryId; 2] {
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let theme = Preferences::default().resolve(themes::ALL, noon).unwrap();
        let screen = Screen {
            area: Bounds::new(0, 0, 800, 600),
            scale: Scale::new(100).unwrap(),
        };
        let mut manager = WindowManager::new(crate::style(&theme), alloc::vec![screen]);
        let client = manager.connect(Program::new("Prova")).unwrap();
        [1, 2].map(|window| {
            let window = WindowId(window);
            let open = Request::Open {
                window,
                size: Size::new(300, 200).unwrap(),
                minimum: Size::new(50, 50).unwrap(),
                title: Title::new("Prova"),
            };
            manager.request(client, &open).unwrap();
            let events = manager.events(client);
            let configuration = events.iter().find_map(|event| match event.kind {
                EventKind::Configured(configuration) => Some(configuration),
                _ => None,
            });
            let configuration = configuration.unwrap();
            let length = Layout::new(configuration.size).length();
            let memory = manager.attach(client, window, configuration.number, length);
            manager.sent(client, events.len());
            memory.unwrap().unwrap()
        })
    }

    fn origin(memory: MemoryId, width: i32, height: i32) -> Origin {
        let size = Size::new(8, 8).unwrap();
        Origin {
            source: Content {
                memory,
                image: Image::First,
                layout: Layout::new(size),
                size,
                scale: Scale::new(100).unwrap(),
            },
            width,
            height,
            samples: 2,
        }
    }

    /// Righe che si calcolano di nuovo.
    fn read(thumbnail: &mut Thumbnail) -> Vec<i32> {
        let mut read = Vec::new();
        for y in 0..4 {
            let row = thumbnail.row(y, |row| {
                row.fill(y as u8 + 1);
                read.push(y);
            });
            assert_eq!(row, [y as u8 + 1; 8]);
        }
        read
    }

    #[test]
    fn a_row_is_computed_again_only_after_a_change() {
        let [memory, _] = memories();
        let mut thumbnail = Thumbnail::new(origin(memory, 2, 4), 0).unwrap();
        assert_eq!(read(&mut thumbnail), [0, 1, 2, 3]);
        assert!(read(&mut thumbnail).is_empty());
        thumbnail.forget(Zone::new(0, 1, 1, 3));
        assert_eq!(read(&mut thumbnail), [1, 2]);
        // Anche oltre i bordi, o altrove.
        thumbnail.forget(Zone::new(0, -5, 1, 1));
        thumbnail.forget(Zone::new(0, 3, 1, 90));
        thumbnail.forget(Zone::new(0, -9, 0, -9));
        assert_eq!(read(&mut thumbnail), [0, 3]);
    }

    #[test]
    fn another_size_or_memory_is_another_thumbnail() {
        let [memory, other] = memories();
        let thumbnail = || Thumbnail::new(origin(memory, 2, 4), 0).unwrap();
        // L'altra immagine della stessa memoria è uguale, tranne dove il programma dice di averla cambiata.
        let mut second = origin(memory, 2, 4);
        second.source.image = Image::Second;
        assert!(thumbnail().follow(second));
        assert!(!thumbnail().follow(origin(other, 2, 4)));
        assert!(!thumbnail().follow(origin(memory, 2, 5)));
    }

    #[test]
    fn all_together_they_stay_within_the_limit() {
        let large = origin(memories()[0], 2048, 2048);
        assert!(Thumbnail::new(large, 0).is_some());
        assert!(Thumbnail::new(large, 1).is_none());
    }
}
