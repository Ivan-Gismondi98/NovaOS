#![doc = "Immagini e misure del prototipo grafico; vedere `lib.rs`."]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use nova_theme::{TextScale, Theme, themes};
use nova_ui_core::{Action, Frame, Interaction, Scene};
use nova_ui_prototype::desktop::{Desktop, Folder, QUICK_BUTTON};
use nova_ui_prototype::engine::{Engine, Target};
use nova_ui_prototype::icons::IconStore;
use nova_ui_prototype::skia::SkiaEngine;
use nova_ui_prototype::vello::VelloEngine;
use nova_ui_prototype::wallpaper;
use tiny_skia::Pixmap;

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "Uso:
  nova-ui-prototype immagini <uscita> [cartella da mostrare]
  nova-ui-prototype misure
  nova-ui-prototype semantica";
const SCREEN: (f32, f32) = (1536.0, 864.0);
const SAMPLES: usize = 60;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let outcome = match arguments.as_slice() {
        ["immagini", output] => images(Path::new(output), Path::new(".")),
        ["immagini", output, folder] => images(Path::new(output), Path::new(folder)),
        ["misure"] => measure(),
        ["semantica"] => semantics(),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Errore: {error}");
            ExitCode::FAILURE
        }
    }
}

fn engines() -> [(&'static str, Box<dyn Engine>); 2] {
    [
        ("vello", Box::new(VelloEngine::new(false))),
        ("skia", Box::new(SkiaEngine::new())),
    ]
}

fn desktop(theme: &Theme, folder: &Path) -> Outcome<Desktop> {
    let folder: PathBuf = folder.canonicalize()?;
    Ok(Desktop::new(theme.id, Folder::read(folder)?)?)
}

fn images(output: &Path, folder: &Path) -> Outcome {
    std::fs::create_dir_all(output)?;
    for (engine_name, mut engine) in engines() {
        for theme in themes::ALL {
            let mut desktop = desktop(theme, folder)?;
            for percent in [100, 200] {
                let mut preferences = desktop.preferences();
                preferences.text_scale = TextScale::from_percent(percent).ok_or("scala")?;
                desktop.set_preferences(preferences)?;
                if percent > 100 {
                    // Chiude i Controlli rapidi, che coprirebbero le impostazioni.
                    desktop.apply(Action::Activate(QUICK_BUTTON))?;
                }
                let layers = desktop.layers(SCREEN.0, SCREEN.1);
                let frame = Frame::new(desktop.theme(), layers, engine.as_ref());
                for problem in frame.problems() {
                    println!("{} {percent}% {engine_name}: {problem:?}", theme.name);
                }
                let scene = frame.paint(&Interaction::default());
                let mut pixmap = wallpaper::load(theme.id, 1920, 1080)?;
                let mut icons = IconStore::new(desktop.theme().theme.folder);
                let target = Target {
                    frame: &mut pixmap,
                    scale: 1.25,
                };
                engine.render(&scene, target, &mut icons)?;
                let name = format!("{}-{percent}-{engine_name}.png", theme.id.0);
                pixmap.save_png(output.join(name))?;
            }
        }
    }
    Ok(())
}

struct Case {
    name: &'static str,
    size: (u32, u32),
    solid: bool,
}

fn measure() -> Outcome {
    println!("Tempi in millisecondi, {SAMPLES} campioni per riga, un solo thread.\n");
    println!("| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |");
    println!("|---|---|---:|---:|---:|---:|---:|---:|");
    let cases = [
        ("1920×1080, vetro", (1920, 1080), false),
        ("1920×1080, solido", (1920, 1080), true),
        ("3840×2160, vetro", (3840, 2160), false),
        ("3840×2160, solido", (3840, 2160), true),
    ];
    for (_, mut engine) in engines() {
        for (name, size, solid) in cases {
            measure_case(engine.as_mut(), &Case { name, size, solid })?;
        }
    }
    println!("\n| Librerie | Operazione | Mediana |\n|---|---|---:|");
    for (_, engine) in engines() {
        let desktop = desktop(&themes::COSMIC, Path::new("."))?;
        let mut times = Vec::new();
        let mut scene = Scene::default();
        for _ in 0..SAMPLES {
            let started = Instant::now();
            let layers = desktop.layers(SCREEN.0, SCREEN.1);
            let frame = Frame::new(desktop.theme(), layers, engine.as_ref());
            scene = frame.paint(&Interaction::default());
            times.push(started.elapsed());
        }
        println!(
            "| {} | Disposizione e scena ({} comandi) | {:.2} |",
            engine.name(),
            scene.commands.len(),
            milliseconds(percentile(&mut times, 50))
        );
    }
    Ok(())
}

fn measure_case(engine: &mut dyn Engine, case: &Case) -> Outcome {
    let mut desktop = desktop(&themes::COSMIC, Path::new("."))?;
    let mut preferences = desktop.preferences();
    preferences.reduced_transparency = case.solid;
    desktop.set_preferences(preferences)?;
    let layers = desktop.layers(SCREEN.0, SCREEN.1);
    let frame = Frame::new(desktop.theme(), layers, engine);
    let scene = frame.paint(&Interaction::default());
    let (width, height) = case.size;
    let background = wallpaper::load(themes::COSMIC.id, width, height)?;
    let mut icons = IconStore::new(desktop.theme().theme.folder);
    let mut pixmap = Pixmap::new(width, height).ok_or("dimensioni")?;
    let (mut totals, mut blurs, mut copies) = (Vec::new(), Vec::new(), Vec::new());
    let mut first = Duration::ZERO;
    for sample in 0..=SAMPLES {
        let started = Instant::now();
        pixmap.data_mut().copy_from_slice(background.data());
        let copied = started.elapsed();
        let target = Target {
            frame: &mut pixmap,
            scale: width as f32 / SCREEN.0,
        };
        let timing = engine.render(&scene, target, &mut icons)?;
        let total = started.elapsed();
        // Il primo disegno converte icone e caratteri: fa storia a sé.
        if sample == 0 {
            first = total;
        } else {
            totals.push(total);
            blurs.push(timing.blur);
            copies.push(copied);
        }
    }
    println!(
        "| {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |",
        engine.name(),
        case.name,
        milliseconds(first),
        milliseconds(percentile(&mut totals, 50)),
        milliseconds(percentile(&mut totals, 95)),
        milliseconds(percentile(&mut totals, 99)),
        milliseconds(percentile(&mut blurs, 50)),
        milliseconds(percentile(&mut copies, 50)),
    );
    Ok(())
}

fn percentile(samples: &mut [Duration], percent: usize) -> Duration {
    samples.sort_unstable();
    let index = (samples.len() * percent).div_ceil(100).max(1) - 1;
    samples.get(index).copied().unwrap_or_default()
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn semantics() -> Outcome {
    let desktop = desktop(&themes::PURE, Path::new("."))?;
    let engine = VelloEngine::new(false);
    let layers = desktop.layers(SCREEN.0, SCREEN.1);
    let frame = Frame::new(desktop.theme(), layers, &engine);
    for node in frame.semantics(&Interaction::default()) {
        let indent = if node.parent.is_some() { "  " } else { "" };
        print!("{indent}{:?}: {}", node.role, node.name);
        if let Some(value) = &node.value {
            print!(" = {value}");
        }
        if let Some(toggled) = node.toggled {
            print!(" [{toggled:?}]");
        }
        if let Some(description) = &node.description {
            print!(" ({description})");
        }
        println!("{}", if node.disabled { " non attivo" } else { "" });
    }
    Ok(())
}
