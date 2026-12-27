//! Schermo preparato dal firmware.

use nova_boot_protocol::{RawColorMask, RawFramebuffer};
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::console::gop::{GraphicsOutput, PixelFormat};

/// Descrive lo schermo, dopo avergli chiesto le dimensioni indicate. Se non le ha restano quelle attuali.
pub(crate) fn prepare(size: Option<(usize, usize)>) -> Option<RawFramebuffer> {
    let handle = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
    let params = OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: l'uso esclusivo spegnerebbe la console che mostra gli errori. Durante questa funzione nessun
    // altro programma è in esecuzione, e la console scrive solo quando glielo si chiede.
    let mut screen = unsafe {
        boot::open_protocol::<GraphicsOutput>(params, OpenProtocolAttributes::GetProtocol)
    }
    .ok()?;
    if let Some(size) = size
        && screen.current_mode_info().resolution() != size
    {
        let mode = screen
            .modes()
            .find(|mode| mode.info().resolution() == size && colors(mode.info()).is_some());
        if let Some(mode) = mode {
            screen.set_mode(&mode).ok()?;
        }
    }
    let info = screen.current_mode_info();
    let [red, green, blue] = colors(&info)?;
    let (width, height) = info.resolution();
    let small = |value: usize| u32::try_from(value).ok();
    Some(RawFramebuffer {
        physical_base: screen.frame_buffer().as_mut_ptr().addr() as u64,
        width: small(width)?,
        height: small(height)?,
        pitch: small(info.stride().checked_mul(4)?)?,
        bits_per_pixel: 32,
        red,
        green,
        blue,
    })
}

/// Posizione di rosso, verde e blu in un pixel di 32 bit. `None` se i pixel non si possono scrivere.
fn colors(info: &uefi::proto::console::gop::ModeInfo) -> Option<[RawColorMask; 3]> {
    let byte = |shift| RawColorMask { size: 8, shift };
    match info.pixel_format() {
        PixelFormat::Rgb => Some([byte(0), byte(8), byte(16)]),
        PixelFormat::Bgr => Some([byte(16), byte(8), byte(0)]),
        PixelFormat::Bitmask => {
            let mask = info.pixel_bitmask()?;
            // I pixel possono occupare meno di 32 bit, che è l'unica forma prevista.
            let all = mask.red | mask.green | mask.blue | mask.reserved;
            (all == u32::MAX).then_some([mask.red, mask.green, mask.blue].map(|mask| {
                RawColorMask {
                    size: mask.count_ones() as u8,
                    shift: mask.trailing_zeros() as u8,
                }
            }))
        }
        PixelFormat::BltOnly => None,
    }
}
