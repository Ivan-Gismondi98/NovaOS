//! Immagini della pagina, nella memoria condivisa.

use std::cell::Cell;
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::rc::Rc;

use dpi::PhysicalSize;
use euclid::Scale;
use euclid::default::{Box2D, Size2D};
use nova_engine_protocol::Size;
use servo::{
    DeviceIndependentPixel, DevicePixel, RenderingContext, SoftwareRenderingContext, WebView,
};

use crate::page::Page;

pub(crate) struct Canvas {
    context: Rc<SoftwareRenderingContext>,
    memory: File,
    size: Size,
    /// Pixel per ogni punto, in percentuale.
    percent: u16,
    /// Il browser non ha ancora copiato l'ultima immagine.
    is_busy: Cell<bool>,
}

fn physical(size: Size) -> PhysicalSize<u32> {
    PhysicalSize::new(size.width.into(), size.height.into())
}

impl Canvas {
    pub(crate) fn new(memory: &Path, size: Size) -> Result<Self, Box<dyn Error>> {
        let memory = OpenOptions::new().write(true).open(memory)?;
        let context = SoftwareRenderingContext::new(physical(size))
            .map_err(|error| format!("nessun contesto grafico: {error:?}"))?;
        context
            .make_current()
            .map_err(|error| format!("contesto grafico non utilizzabile: {error:?}"))?;
        Ok(Self {
            context: Rc::new(context),
            memory,
            size,
            percent: 100,
            is_busy: Cell::new(false),
        })
    }

    pub(crate) fn context(&self) -> Rc<SoftwareRenderingContext> {
        self.context.clone()
    }

    pub(crate) fn resize(&mut self, view: Option<&WebView>, size: Size) {
        if self.size != size {
            self.size = size;
            match view {
                Some(view) => view.resize(physical(size)),
                None => self.context.resize(physical(size)),
            }
        }
    }

    pub(crate) fn scale(&self) -> Scale<f32, DeviceIndependentPixel, DevicePixel> {
        Scale::new(f32::from(self.percent) / 100.0)
    }

    pub(crate) fn rescale(&mut self, view: Option<&WebView>, percent: u16) {
        if self.percent != percent {
            self.percent = percent;
            if let Some(view) = view {
                view.set_hidpi_scale_factor(self.scale());
            }
        }
    }

    /// Questa scheda sta per essere mostrata: nel frattempo la finestra può essere cambiata.
    pub(crate) fn adopt(&self, view: &WebView) {
        view.resize(physical(self.size));
        view.set_hidpi_scale_factor(self.scale());
    }

    pub(crate) fn release(&self) {
        self.is_busy.set(false);
    }

    /// Disegna, se la pagina è cambiata e la memoria è libera.
    pub(crate) fn draw(&self, view: &WebView, page: &Page) -> Option<Size> {
        if self.is_busy.get() || !page.take_change() {
            return None;
        }
        let begin = std::time::Instant::now();
        view.paint();
        let painted = begin.elapsed();
        let [width, height] = [self.size.width, self.size.height].map(i32::from);
        let area = Box2D::from_size(Size2D::new(width, height));
        let image = self.context.read_to_image(area.cast_unit())?;
        let read = begin.elapsed();
        if image.as_raw().len() != self.size.length() {
            return None;
        }
        if let Err(error) = self.memory.write_all_at(image.as_raw(), 0) {
            eprintln!("immagine non consegnata: {error}");
            return None;
        }
        self.is_busy.set(true);
        measure(painted, read - painted, begin.elapsed() - read, self.size);
        Some(self.size)
    }
}

/// Solo per le misure: tempi medi e massimi di un disegno, ogni cento immagini.
fn measure(paint: std::time::Duration, read: std::time::Duration, write: std::time::Duration, size: Size) {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};
    thread_local! {
        static SUM: RefCell<(u32, [Duration; 3], Duration, Option<Instant>)> = const { RefCell::new((0, [Duration::ZERO; 3], Duration::ZERO, None)) };
    }
    SUM.with_borrow_mut(|(count, sums, longest, start)| {
        let start_time = *start.get_or_insert_with(Instant::now);
        *count += 1;
        for (sum, value) in sums.iter_mut().zip([paint, read, write]) {
            *sum += value;
        }
        *longest = (*longest).max(paint + read + write);
        if *count == 100 {
            let [paint, read, write] = sums.map(|sum| sum.as_secs_f32() * 10.0);
            eprintln!(
                "Misura motore: {}x{}, 100 immagini in {} ms, disegno {paint:.1}, lettura {read:.1}, copia {write:.1}, massimo {} ms",
                size.width, size.height, start_time.elapsed().as_millis(), longest.as_millis()
            );
            (*count, *sums, *longest, *start) = (0, [Duration::ZERO; 3], Duration::ZERO, None);
        }
    });
}
