//! Lettura degli schermi, prima che questo programma mostri la propria finestra.

use std::time::{Duration, Instant};

use nova_display_client::{Capture, Display, EVENTS_LENGTH, Error, EventKind, Size};
use nova_display_protocol::{Denial, Operation, PIXEL_LENGTH, Request};
use nova_ui::Options;

use crate::{MINIMUM, Picture, SIZE, TITLE};

const TIMEOUT: Duration = Duration::from_secs(5);

const FAILED: &str = "Lo schermo non si può leggere in questo momento. Riprova.";
const FORBIDDEN: &str = "RustyShot non ha il permesso di leggere lo schermo.";

/// Finestra di RustyShot.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// Attende l'evento scelto da `choose`, senza superare [`TIMEOUT`] in tutto.
fn wait<T>(display: &Display, mut choose: impl FnMut(EventKind) -> Option<T>) -> Result<T, Error> {
    let end = Instant::now() + TIMEOUT;
    let mut buffer = [0; EVENTS_LENGTH];
    loop {
        let rest = end.saturating_duration_since(Instant::now());
        for event in display.receive(&mut buffer, Some(rest))? {
            if let Some(found) = choose(event.kind) {
                return Ok(found);
            }
        }
        if rest.is_zero() {
            return Err(Error::TimedOut);
        }
    }
}

/// Un'immagine per ogni schermo in uso.
pub fn capture(display: &Display) -> Result<Vec<Picture>, &'static str> {
    let failed = |error| {
        eprintln!("RustyShot: {error:?}");
        FAILED
    };
    display
        .send(&Request::DescribeScreens, None)
        .map_err(failed)?;
    let mut screens = Vec::new();
    wait(display, |event| match event {
        EventKind::ScreenDescribed(screen) => {
            screens.push(screen);
            None
        }
        EventKind::TransparencyMeasured(_) => Some(()),
        _ => None,
    })
    .map_err(failed)?;
    let mut pictures = Vec::new();
    for screen in screens {
        let request = Capture::request(display, screen.index.into(), screen.size);
        let image = request.map_err(failed)?;
        let result = wait(display, |event| match event {
            EventKind::Captured(size) => Some(Ok(size)),
            EventKind::Denied(Operation::Capture, denial) => Some(Err(denial)),
            _ => None,
        });
        match result.map_err(failed)? {
            Ok(size) if size == screen.size => {}
            Err(Denial::Permission) => return Err(FORBIDDEN),
            // Lo schermo è cambiato proprio adesso, o si è bloccato.
            Ok(_) | Err(_) => return Err(FAILED),
        }
        let length = screen.size.width() as usize * PIXEL_LENGTH;
        let picture = Picture::new(screen.size.width(), screen.size.height(), |y, row| {
            image.read(y as usize * length, row);
        });
        pictures.push(picture.map_err(|error| {
            eprintln!("RustyShot: {error}");
            FAILED
        })?);
    }
    if pictures.is_empty() {
        return Err(FAILED);
    }
    Ok(pictures)
}
