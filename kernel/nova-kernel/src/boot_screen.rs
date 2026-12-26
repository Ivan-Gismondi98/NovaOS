//! Disegna la schermata di avvio nella memoria video, se il loader ne ha fornita una.

use core::ptr;
use core::sync::atomic::{Ordering, fence};

use nova_boot_protocol::{BootInfo, Framebuffer};
use nova_boot_screen::BootScreen;
use nova_hal::{Cache, PAGE_SIZE};

use crate::memory::{self, MemoryError};

/// Lo schermo è facoltativo: un problema si segnala e l'avvio continua.
pub(crate) fn show(info: &BootInfo<'_>) {
    // Un framebuffer non valido è già stato segnalato nel riepilogo.
    let Ok(Some(screen)) = info.framebuffer() else {
        return;
    };
    match map(&screen) {
        Ok(video) => {
            let image = BootScreen::new(&screen);
            video.each_pixel(|x, y, pixel| {
                // SAFETY: `each_pixel` fornisce solo indirizzi allineati dentro alla mappatura.
                unsafe { pixel.write_volatile(image.pixel(x, y)) }
            });
            // Le scritture possono essere ancora in attesa nel processore.
            fence(Ordering::SeqCst);
            println!("Schermata di avvio mostrata");
        }
        Err(error) => println!("Schermata di avvio assente: {error:?}"),
    }
}

/// Rilegge la memoria video e conta i pixel diversi da quelli della schermata di avvio.
pub(crate) fn wrong_pixels(screen: &Framebuffer) -> Result<usize, MemoryError> {
    let image = BootScreen::new(screen);
    compare(screen, |x, y| image.pixel(x, y))
}

/// Rilegge la memoria video e conta i pixel diversi da `expected`. Serve alle prove.
pub(crate) fn compare(
    screen: &Framebuffer,
    expected: impl Fn(u32, u32) -> u32,
) -> Result<usize, MemoryError> {
    let used = [screen.red, screen.green, screen.blue]
        .into_iter()
        .fold(0, |bits, color| {
            bits | (((1_u64 << color.size) - 1) << color.shift) as u32
        });
    let mut wrong = 0;
    map(screen)?.each_pixel(|x, y, pixel| {
        // SAFETY: come in `show`.
        let found = unsafe { pixel.read_volatile() };
        // I bit che non appartengono a un colore possono avere qualunque valore.
        wrong += usize::from(found & used != expected(x, y) & used);
    });
    Ok(wrong)
}

struct Video {
    start: *mut u8,
    width: u32,
    height: u32,
    pitch: u32,
}

impl Video {
    fn each_pixel(&self, mut action: impl FnMut(u32, u32, *mut u32)) {
        for y in 0..self.height {
            for x in 0..self.width {
                let offset = y as usize * self.pitch as usize + x as usize * 4;
                action(x, y, self.start.wrapping_add(offset).cast());
            }
        }
    }
}

fn map(screen: &Framebuffer) -> Result<Video, MemoryError> {
    let start = screen.range.start();
    let first_page = start & !(PAGE_SIZE - 1);
    let length = (screen.range.end() - first_page).next_multiple_of(PAGE_SIZE);
    let address =
        memory::map_outside(first_page, length, Cache::WriteCombining)? + (start - first_page);
    Ok(Video {
        start: ptr::with_exposed_provenance_mut(address as usize),
        width: screen.width,
        height: screen.height,
        pitch: screen.pitch,
    })
}
