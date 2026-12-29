//! Schermata di avvio: il simbolo di NOVA al centro di uno sfondo scuro, oppure messaggi di testo.
//!
//! Calcola il colore di ogni pixel e non tocca la memoria video, che appartiene al kernel.
#![no_std]

mod log;
pub mod text;

pub use log::Log;

pub use nova_boot_protocol::ColorMask;
use nova_boot_protocol::Framebuffer;

/// Simbolo quadrato già disegnato sullo sfondo: tre byte per pixel, senza intestazione.
const LOGO: &[u8] = include_bytes!("../assets/simbolo.rgb");
const LOGO_SIDE: u32 = 256;
/// Uguale allo sfondo del simbolo, così i bordi non si vedono.
pub const BACKGROUND: [u8; 3] = [0x05, 0x08, 0x12];
/// Lato minore dello schermo da cui il simbolo si mostra intero invece che a metà.
const LARGE_SCREEN: u32 = 1440;

#[derive(Clone, Copy, Debug)]
pub struct BootScreen {
    colors: Colors,
    left: u32,
    top: u32,
    side: u32,
}

impl BootScreen {
    pub fn new(screen: &Framebuffer) -> Self {
        let shortest = screen.width.min(screen.height);
        let side = if shortest >= LARGE_SCREEN {
            LOGO_SIDE
        } else if shortest >= LOGO_SIDE / 2 {
            LOGO_SIDE / 2
        } else {
            // Schermo troppo piccolo: resta solo lo sfondo.
            0
        };
        Self {
            colors: Colors::new(screen),
            left: (screen.width - side) / 2,
            top: (screen.height - side) / 2,
            side,
        }
    }

    /// Valore da scrivere nella memoria video per il pixel indicato.
    pub fn pixel(&self, x: u32, y: u32) -> u32 {
        let color = match (x.checked_sub(self.left), y.checked_sub(self.top)) {
            (Some(x), Some(y)) if x < self.side && y < self.side => self.logo(x, y),
            _ => BACKGROUND,
        };
        self.colors.encode(color)
    }

    /// Media dei pixel del simbolo che cadono in uno dello schermo.
    fn logo(&self, x: u32, y: u32) -> [u8; 3] {
        let step = LOGO_SIDE / self.side;
        core::array::from_fn(|channel| {
            let mut sum = 0;
            for row in y * step..(y + 1) * step {
                for column in x * step..(x + 1) * step {
                    let index = (row * LOGO_SIDE + column) as usize * 3 + channel;
                    sum += u32::from(LOGO[index]);
                }
            }
            ((sum + step * step / 2) / (step * step)) as u8
        })
    }
}

/// Posizione di rosso, verde e blu in un pixel.
#[derive(Clone, Copy, Debug)]
struct Colors([ColorMask; 3]);

impl Colors {
    fn new(screen: &Framebuffer) -> Self {
        Self([screen.red, screen.green, screen.blue])
    }

    fn encode(&self, color: [u8; 3]) -> u32 {
        let parts = self.0.into_iter().zip(color);
        parts.fold(0, |pixel, (mask, value)| pixel | encode(mask, value))
    }
}

/// Porta un colore da 8 bit alla dimensione e alla posizione richieste dallo schermo.
fn encode(mask: ColorMask, value: u8) -> u32 {
    let maximum = (1_u64 << mask.size) - 1;
    let scaled = (u64::from(value) * maximum + 127) / 255;
    (scaled << mask.shift) as u32
}

#[cfg(test)]
mod tests {
    use nova_boot_protocol::PhysRange;

    use super::*;

    pub(crate) fn screen(width: u32, height: u32) -> Framebuffer {
        let color = |shift| ColorMask { size: 8, shift };
        Framebuffer {
            range: PhysRange::new(0x8000_0000, u64::from(width * height * 4)).unwrap(),
            width,
            height,
            pitch: width * 4,
            red: color(16),
            green: color(8),
            blue: color(0),
        }
    }

    #[test]
    fn the_image_has_the_expected_size() {
        assert_eq!(LOGO.len(), (LOGO_SIDE * LOGO_SIDE * 3) as usize);
    }

    #[test]
    fn the_logo_is_centered_on_a_plain_background() {
        for (width, height, side) in [(1280, 800, 128), (3840, 2160, 256)] {
            let screen = BootScreen::new(&screen(width, height));
            let mut bounds = [width, height, 0, 0];
            for y in 0..height {
                for x in 0..width {
                    if screen.pixel(x, y) != 0x0005_0812 {
                        bounds[0] = bounds[0].min(x);
                        bounds[1] = bounds[1].min(y);
                        bounds[2] = bounds[2].max(x + 1);
                        bounds[3] = bounds[3].max(y + 1);
                    }
                }
            }
            let [left, top, right, bottom] = bounds;
            assert!(right - left > side / 2 && right - left <= side);
            assert!(bottom - top > side / 2 && bottom - top <= side);
            assert!((left + right).abs_diff(width) <= 4, "{bounds:?}");
            assert!((top + bottom).abs_diff(height) <= 4, "{bounds:?}");
        }
    }

    #[test]
    fn small_screens_show_the_background_only() {
        let screen = BootScreen::new(&screen(100, 60));
        assert!((0..60).all(|y| (0..100).all(|x| screen.pixel(x, y) == 0x0005_0812)));
    }

    #[test]
    fn colors_follow_the_screen_format() {
        let mask = |size, shift| ColorMask { size, shift };
        assert_eq!(encode(mask(8, 16), 0x12), 0x12_0000);
        assert_eq!(encode(mask(10, 20), 255), 1023 << 20);
        assert_eq!(encode(mask(5, 0), 255), 31);
        assert_eq!(encode(mask(32, 0), 255), u32::MAX);
    }
}
