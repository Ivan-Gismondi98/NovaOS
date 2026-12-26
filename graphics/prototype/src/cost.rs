//! Costo della trasparenza, misurato sul computer in uso.

use std::time::{Duration, Instant};

use nova_ui_core::{Frame, Interaction, Scene, WidgetId};
use tiny_skia::Pixmap;

use crate::desktop::{Desktop, DesktopError, SETTINGS};
use crate::engine::Engine;
use crate::icons::IconStore;
use crate::retained::Retained;

/// Tempo mediano per ridisegnare lo schermo mentre si sposta una finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransparencyCost {
    pub without: Duration,
    pub with: Duration,
}

/// Come si decide se usare la trasparenza.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransparencyMode {
    /// Dipende dalla misura sul computer in uso, secondo una regola fissa.
    #[default]
    Automatic,
    On,
    Off,
}

impl TransparencyMode {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::On, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Spenta",
            Self::On => "Accesa",
            Self::Automatic => "Auto",
        }
    }

    /// Senza una misura la modalità automatica sceglie il caso più veloce.
    pub fn is_on(self, cost: Option<TransparencyCost>) -> bool {
        match self {
            Self::Off => false,
            Self::On => true,
            Self::Automatic => cost.is_some_and(|cost| cost.with <= AUTOMATIC_LIMIT),
        }
    }
}

/// Metà della durata di un'immagine a 60 Hz: il resto serve alle applicazioni.
pub const AUTOMATIC_LIMIT: Duration = Duration::from_micros(8_333);

/// Misura il tema attivo con e senza trasparenza. Un campione richiede due disegni.
///
/// I due casi si alternano, così un rallentamento del computer pesa su entrambi.
pub fn measure(
    desktop: &Desktop,
    engine: &mut dyn Engine,
    background: &Pixmap,
    size: (f32, f32),
    samples: usize,
) -> Result<TransparencyCost, Box<dyn std::error::Error>> {
    let scale = background.width() as f32 / size.0;
    let mut icons = IconStore::new(desktop.theme().theme.folder);
    let mut cases = Vec::new();
    for transparency in [false, true] {
        let scenes = movement(desktop, transparency, &*engine, size)?;
        let mut retained = Retained::new(background.clone(), scale);
        for scene in &scenes {
            retained.update(scene.clone(), engine, &mut icons)?;
        }
        cases.push((scenes, retained, Vec::with_capacity(samples)));
    }
    for sample in 0..samples {
        for (scenes, retained, times) in &mut cases {
            let scene = scenes[sample % 2].clone();
            let started = Instant::now();
            retained.update(scene, engine, &mut icons)?;
            times.push(started.elapsed());
        }
    }
    let mut medians = cases.into_iter().map(|(_, _, times)| median(times));
    Ok(TransparencyCost {
        without: medians.next().unwrap_or_default(),
        with: medians.next().unwrap_or_default(),
    })
}

/// La stessa schermata prima e dopo un piccolo spostamento della finestra.
fn movement(
    desktop: &Desktop,
    transparency: bool,
    engine: &dyn Engine,
    size: (f32, f32),
) -> Result<[Scene; 2], DesktopError> {
    let theme = desktop.theme_with_transparency(transparency)?;
    let scene = |x: f32, y: f32| {
        let mut layers = desktop.layers(size.0, size.1);
        shift(&mut layers, SETTINGS, x, y);
        Frame::new(&theme, layers, engine).paint(&Interaction::default())
    };
    Ok([scene(-8.0, 4.0), scene(0.0, 0.0)])
}

pub fn shift(layers: &mut [nova_ui_core::Layer], id: WidgetId, x: f32, y: f32) {
    for layer in layers.iter_mut().filter(|layer| layer.id == id) {
        layer.rect.x += x;
        layer.rect.y += y;
    }
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort_unstable();
    times.get(times.len() / 2).copied().unwrap_or_default()
}
