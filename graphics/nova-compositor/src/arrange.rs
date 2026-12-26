use nova_display_protocol::Scale;
use nova_window_manager::{Bounds, Screen};

/// Punti per pollice da cui il testo a grandezza naturale è troppo piccolo, e ingrandimento scelto.
const DENSITIES: [(u32, Scale); 3] = [(216, percent(200)), (144, percent(150)), (0, Scale::NORMAL)];

const fn percent(value: u16) -> Scale {
    match Scale::new(value) {
        Some(scale) => scale,
        None => panic!("ingrandimento errato"),
    }
}

/// Schermo largo `width` e alto `height` pixel, alla destra di `previous`. `width_mm` è la larghezza
/// fisica, zero se non si conosce.
pub fn arrange(previous: Option<Screen>, width: u32, height: u32, width_mm: u32) -> Screen {
    let density = (width * 254).checked_div(width_mm * 10).unwrap_or_default();
    let scale = DENSITIES
        .into_iter()
        .find(|(least, _)| density >= *least)
        .map_or(Scale::NORMAL, |(_, scale)| scale);
    // Per eccesso: una finestra ingrandita non deve lasciare scoperti gli ultimi pixel.
    let points = |pixels: u32| {
        (pixels * 100)
            .div_ceil(u32::from(scale.percent()))
            .cast_signed()
    };
    let left = previous.map_or(0, |screen| screen.area.right());
    Screen {
        area: Bounds::new(left, 0, points(width), points(height)),
        scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_screens_are_enlarged() {
        for (width, height, millimeters, percent, points) in [
            (1920, 1080, 530, 100, (1920, 1080)),
            (3840, 2160, 600, 150, (2560, 1440)),
            (3840, 2160, 340, 200, (1920, 1080)),
            (1366, 768, 0, 100, (1366, 768)),
            (2561, 1441, 400, 150, (1708, 961)),
        ] {
            let screen = arrange(None, width, height, millimeters);
            assert_eq!(screen.scale.percent(), percent, "{width}");
            assert_eq!((screen.area.width, screen.area.height), points);
        }
    }

    #[test]
    fn screens_stand_side_by_side() {
        let first = arrange(None, 1920, 1080, 0);
        let second = arrange(Some(first), 1280, 800, 0);
        assert_eq!(second.area, Bounds::new(1920, 0, 1280, 800));
    }
}
