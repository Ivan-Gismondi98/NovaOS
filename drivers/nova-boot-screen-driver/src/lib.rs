//! Schermo di avvio: dichiarazione e driver. Il protocollo per i client è in `nova-screen`.
//!
//! È la riserva per le schede grafiche senza un driver proprio. Copia le immagini del client in quella
//! lasciata dal firmware, senza toccare la scheda: dimensione e frequenza non cambiano mai e manca il
//! puntatore.

#![no_std]

mod pixels;

use core::sync::atomic::{Ordering, fence};

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::device::Control;
use nova_rt::memory::{Mapping, SharedMemory};
use nova_screen::{Area, Description, MAX_SIDE, PIXEL, PROTOCOL, Size};
use nova_screen_server::{Card, Owner};

use crate::pixels::Video;

/// Classe PCI delle schede grafiche. Un driver dichiarato per il modello preciso ha la precedenza.
const DISPLAY: u8 = 3;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "schermo-avvio",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        // VGA, 3D e altre.
        Some(Match::Class {
            class: DISPLAY,
            subclass: 0x00,
        }),
        Some(Match::Class {
            class: DISPLAY,
            subclass: 0x02,
        }),
        Some(Match::Class {
            class: DISPLAY,
            subclass: 0x80,
        }),
        None,
    ],
    memory_access: false,
    is_realtime: false,
    pages: 400,
    response_limit: 10_000,
};

pub struct BootScreenDriver {
    card: BootCard,
    owner: Owner,
}

struct BootCard {
    description: Description,
    /// Manca fino alla prima immagine: prima di allora sullo schermo possono comparire i messaggi del kernel,
    /// utili se il sistema non trova il proprio disco.
    video: Option<Video>,
    image: Option<(Size, Mapping)>,
    // Finché esiste, nessun altro usa la scheda.
    control: Control,
}

impl Driver for BootScreenDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let mode = control.screen_mode()?;
        let description = Description {
            screens: 1,
            width: mode.width.min(MAX_SIDE),
            height: mode.height.min(MAX_SIDE),
            ..Description::default()
        };
        Ok(Self {
            card: BootCard {
                description,
                video: None,
                image: None,
                control,
            },
            owner: Owner::default(),
        })
    }

    fn handle(
        &mut self,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        self.owner.handle(&mut self.card, request, buffer)
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.owner.disconnect(&mut self.card, client)
    }
}

impl Card for BootCard {
    fn screens(&self) -> &[Description] {
        core::slice::from_ref(&self.description)
    }

    fn attach(&mut self, screen: u32, size: Size, memory: &SharedMemory) -> Result<bool, Error> {
        let (Some(length), 0) = (size.length(), screen) else {
            return Ok(false);
        };
        let mapping = memory.map(false).ok();
        let Some(mapping) = mapping.filter(|mapping| mapping.length() >= length) else {
            return Ok(false);
        };
        if self.video.is_none() {
            let (start, mode) = self.control.map_screen()?;
            // SAFETY: il kernel rende accessibile l'immagine descritta da `mode` fino alla fine del programma, e
            // solo questo valore la usa.
            self.video = Some(unsafe { Video::new(start, &mode) });
        }
        // Un'immagine più piccola dello schermo lascia il resto nero.
        self.clear([size.width, size.height]);
        self.image = Some((size, mapping));
        self.copy(Area {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        });
        Ok(true)
    }

    fn detach(&mut self, screen: u32) -> Result<bool, Error> {
        if screen != 0 || self.image.take().is_none() {
            return Ok(false);
        }
        self.clear([0, 0]);
        fence(Ordering::SeqCst);
        Ok(true)
    }

    fn show(&mut self, screen: u32, area: Area) -> Result<bool, Error> {
        let is_valid = |(size, _): &(Size, Mapping)| screen == 0 && size.contains(area);
        if !self.image.as_ref().is_some_and(is_valid) {
            return Ok(false);
        }
        self.copy(area);
        Ok(true)
    }

    fn release(&mut self) -> Result<(), Error> {
        self.detach(0).map(drop)
    }
}

impl BootCard {
    fn clear(&mut self, kept: [u32; 2]) {
        if let Some(video) = &mut self.video {
            video.clear(kept);
        }
    }

    /// Copia una zona dell'immagine, tranne la parte che esce dallo schermo.
    fn copy(&mut self, area: Area) {
        let (Some((size, mapping)), Some(video)) = (&self.image, &mut self.video) else {
            return;
        };
        let [width, height] = video.size();
        let right = (area.x + area.width).min(width);
        let bottom = (area.y + area.height).min(height);
        // Molti punti alla volta, senza occupare troppo stack.
        let mut points = [[0; PIXEL]; 256];
        for y in area.y..bottom {
            for x in (area.x..right).step_by(points.len()) {
                let count = points.len().min((right - x) as usize);
                let points = &mut points[..count];
                let start = (y as usize * size.width as usize + x as usize) * PIXEL;
                mapping.read(start, points.as_flattened_mut());
                video.write(x, y, points);
            }
        }
        // Il processore può trattenere le ultime scritture.
        fence(Ordering::SeqCst);
    }
}
