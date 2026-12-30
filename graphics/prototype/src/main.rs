#![doc = "Immagini e misure del prototipo grafico; vedere `lib.rs`."]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use nova_icons::IconStore;
use nova_interaction::{Button, Key as GestureKey, Modifiers, Operation};
use nova_renderer::VelloEngine;
use nova_theme::{TextScale, Theme, themes};
use nova_ui_core::{Action, Frame, Interaction, Key, Rect, Scene, UiEvent};
use nova_ui_prototype::boot_font;
use nova_ui_prototype::boot_logo;
use nova_ui_prototype::cost::{self, TransparencyMode};
use nova_ui_prototype::desktop::{
    DARK, Desktop, ENTRY, Folder, PAGE, QUICK_BUTTON, SETTINGS, Subject,
};
use nova_ui_prototype::engine::{Engine, retained, target};
use nova_ui_prototype::session::{DeviceEvent, Session};
use nova_ui_prototype::skia::SkiaEngine;
use nova_ui_prototype::wallpaper;
use tiny_skia::Pixmap;

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "Uso:
  nova-ui-prototype immagini <uscita> [cartella da mostrare]
  nova-ui-prototype interazione <uscita> [cartella da mostrare]
  nova-ui-prototype schermate <uscita>
  nova-ui-prototype confronta <schermata> <schermata>
  nova-ui-prototype misure
  nova-ui-prototype semantica
  nova-ui-prototype logo-avvio <file>
  nova-ui-prototype caratteri-avvio <file>";
const SCREEN: (f32, f32) = (1536.0, 864.0);
const DRAWING_STACK: usize = 2 << 20;
const SAMPLES: usize = 60;
/// Bastano per una mediana stabile, in meno di un secondo.
const COST_SAMPLES: usize = 21;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let outcome = match arguments.as_slice() {
        ["immagini", output] => images(Path::new(output), Path::new(".")),
        ["immagini", output, folder] => images(Path::new(output), Path::new(folder)),
        ["interazione", output] => interactions(Path::new(output), Path::new(".")),
        ["interazione", output, folder] => interactions(Path::new(output), Path::new(folder)),
        ["schermate", output] => screens(Path::new(output)),
        ["confronta", one, other] => compare(Path::new(one), Path::new(other)),
        ["misure"] => measure(),
        ["semantica"] => semantics(),
        ["logo-avvio", output] => boot_logo::render()
            .map_err(Into::into)
            .and_then(|image| Ok(std::fs::write(output, image)?)),
        ["caratteri-avvio", output] => {
            std::fs::write(output, boot_font::render()).map_err(Into::into)
        }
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
            let background = wallpaper::load(theme.id, 1920, 1080)?;
            let cost = cost::measure(&desktop, engine.as_mut(), &background, SCREEN, COST_SAMPLES)?;
            desktop.set_transparency_cost(cost)?;
            let cases = [
                (100, false, "100"),
                (100, true, "trasparenza"),
                (200, false, "200"),
            ];
            for (percent, transparency, case) in cases {
                let mut preferences = desktop.preferences();
                preferences.text_scale = TextScale::from_percent(percent).ok_or("scala")?;
                desktop.set_preferences(preferences)?;
                desktop.set_transparency(if transparency {
                    TransparencyMode::On
                } else {
                    TransparencyMode::Automatic
                })?;
                if percent > 100 {
                    // Chiude i Controlli rapidi, che coprirebbero le impostazioni.
                    desktop.apply(Action::Activate(QUICK_BUTTON))?;
                }
                let layers = desktop.layers(SCREEN.0, SCREEN.1);
                let frame = Frame::new(desktop.theme(), layers, engine.as_ref());
                for problem in frame.problems() {
                    println!("{} {case} {engine_name}: {problem:?}", theme.name);
                }
                let scene = frame.paint(&Interaction::default());
                let mut pixmap = background.clone();
                let mut icons = IconStore::new(desktop.theme().theme.folder);
                let target = target(&mut pixmap, 1.25);
                engine.render(&scene, target, &mut icons)?;
                let name = format!("{}-{case}-{engine_name}.png", theme.id.0);
                pixmap.save_png(output.join(name))?;
            }
        }
    }
    Ok(())
}

/// La stessa schermata in ogni tema, uguale su Linux e su NOVA OS: serve a confrontare i due sistemi.
///
/// Un thread per tema: la prova dura meno e più calcoli vettoriali si alternano sui processori.
fn screens(output: &Path) -> Outcome {
    let drawn = std::thread::scope(|scope| {
        let threads: Vec<_> = themes::ALL
            .iter()
            .map(|theme| {
                std::thread::Builder::new()
                    .stack_size(DRAWING_STACK)
                    // Gli errori non passano tra thread: basta il loro testo.
                    .spawn_scoped(scope, || {
                        screen(theme, output).map_err(|error| error.to_string())
                    })
            })
            .collect();
        let join = |thread: std::io::Result<std::thread::ScopedJoinHandle<'_, _>>| {
            thread
                .map_err(|error| error.to_string())?
                .join()
                .unwrap_or_else(|_| Err("disegno interrotto".into()))
        };
        threads.into_iter().map(join).collect::<Vec<_>>()
    });
    for line in drawn {
        println!("{}", line?);
    }
    println!("Schermate disegnate");
    Ok(())
}

/// Disegna due volte la schermata di un tema e descrive i tempi.
fn screen(theme: &Theme, output: &Path) -> Outcome<String> {
    let entries = [("Documenti", true), ("Progetti", true), ("note.txt", false)];
    let mut desktop = Desktop::new(theme.id, Folder::fixed("Prova", &entries))?;
    // La scelta automatica dipende dalla velocità del computer.
    desktop.set_transparency(TransparencyMode::On)?;
    desktop.show_message("Prova di disegno: nessun servizio NOVA");
    let started = Instant::now();
    let background = wallpaper::load(theme.id, 1920, 1080)?;
    let loaded = started.elapsed();
    // Le istruzioni di ogni processore a 64 bit: con altre pochi pixel cambiano di un'unità.
    let mut engine = VelloEngine::new(true);
    let layers = desktop.layers(SCREEN.0, SCREEN.1);
    let scene = Frame::new(desktop.theme(), layers, &engine).paint(&Interaction::default());
    let mut icons = IconStore::new(theme.folder);
    let mut pixmap = background.clone();
    let mut times = [Duration::ZERO; 2];
    for time in &mut times {
        pixmap.data_mut().copy_from_slice(background.data());
        let target = target(&mut pixmap, 1.25);
        let started = Instant::now();
        engine.draw(&scene, target, &mut icons)?;
        *time = started.elapsed();
    }
    pixmap.save_png(output.join(format!("{}.png", theme.id.0)))?;
    let [first, second] = times.map(milliseconds);
    Ok(format!(
        "{}: sfondo {:.0} ms, primo disegno {first:.0} ms, secondo {second:.0} ms",
        theme.name,
        milliseconds(loaded)
    ))
}

/// Riesce se due schermate, di processori diversi, differiscono solo per qualche arrotondamento.
fn compare(one: &Path, other: &Path) -> Outcome {
    const MAXIMUM_POINTS: usize = 20;
    let [one, other] = [Pixmap::load_png(one)?, Pixmap::load_png(other)?];
    if (one.width(), one.height()) != (other.width(), other.height()) {
        return Err("dimensioni diverse".into());
    }
    let [one, other] = [&one, &other].map(|image| image.data().as_chunks::<4>().0);
    let gaps = one.iter().zip(other).map(|(one, other)| {
        let channels = one.iter().zip(other);
        channels.map(|(one, other)| one.abs_diff(*other)).max()
    });
    let gaps: Vec<u8> = gaps.flatten().filter(|gap| *gap > 0).collect();
    let largest = gaps.iter().max().copied().unwrap_or_default();
    println!("Punti diversi: {}, al massimo di {largest}", gaps.len());
    if gaps.len() > MAXIMUM_POINTS || largest > 1 {
        return Err("schermate diverse".into());
    }
    Ok(())
}

/// Momenti dell'interazione, ottenuti inviando gli stessi eventi di un dispositivo.
fn interactions(output: &Path, folder: &Path) -> Outcome {
    std::fs::create_dir_all(output)?;
    let mut engine = VelloEngine::new(false);
    for theme in themes::ALL {
        let background = wallpaper::load(theme.id, 1920, 1080)?;
        let sample = desktop(theme, folder)?;
        let cost = cost::measure(&sample, &mut engine, &background, SCREEN, COST_SAMPLES)?;
        let start = || -> Outcome<Session> {
            let mut desktop = desktop(theme, folder)?;
            desktop.set_transparency_cost(cost)?;
            Ok(Session::new(desktop, SCREEN.0, SCREEN.1))
        };
        let center = |session: &Session, engine: &VelloEngine, id| {
            let rect = session.frame(engine, 0).rect(id);
            rect.map(Rect::center).ok_or("componente assente")
        };
        let save = |session: &Session, engine: &mut VelloEngine, now, name| -> Outcome {
            let scene = session.scene(engine, now);
            let mut pixmap = background.clone();
            let mut icons = IconStore::new(theme.folder);
            let target = target(&mut pixmap, 1.25);
            engine.draw(&scene, target, &mut icons)?;
            Ok(pixmap.save_png(output.join(format!("{}-{name}.png", theme.id.0)))?)
        };

        let mut session = start()?;
        session.desktop.apply(Action::Activate(PAGE.item(1)))?;
        let entry = center(&session, &engine, ENTRY.item(1))?;
        let press = DeviceEvent::ButtonPressed(Button::Left, entry);
        session.handle(&engine, press, 1_000)?;
        save(&session, &mut engine, 2_900, "pressione")?;
        let release = DeviceEvent::ButtonReleased(Button::Left, entry);
        session.handle(&engine, release, 2_900)?;
        save(&session, &mut engine, 2_900, "menu")?;

        let mut session = start()?;
        let mut entries = session.desktop.visible_entries();
        let file = entries.find_map(|(index, entry)| (!entry.folder).then_some(index));
        drop(entries);
        if let Some(file) = file {
            let subject = Subject::Entry(file);
            session.desktop.perform(Operation::Preview, subject)?;
            save(&session, &mut engine, 0, "anteprima")?;
        }

        let mut session = start()?;
        let edit = DeviceEvent::KeyPressed {
            modifiers: Modifiers::SYSTEM,
            key: GestureKey::Character('e'),
            text: None,
        };
        session.handle(&engine, edit, 1_000)?;
        save(&session, &mut engine, 1_000, "modifica")?;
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
    println!("\nRidisegno parziale, con il vetro.\n");
    println!("| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |");
    println!("|---|---|---|---:|---:|---:|");
    for (_, mut engine) in engines() {
        for size in [(1920, 1080), (3840, 2160)] {
            measure_updates(engine.as_mut(), size)?;
        }
    }
    println!("\nCosto della trasparenza mentre si sposta una finestra, mediane.\n");
    println!("| Tema | Schermo | Senza | Con | Differenza |");
    println!("|---|---|---:|---:|---:|");
    let mut engine = VelloEngine::new(false);
    for theme in themes::ALL {
        for (width, height) in [(1920, 1080), (3840, 2160)] {
            let desktop = desktop(theme, Path::new("."))?;
            let background = wallpaper::load(theme.id, width, height)?;
            let cost = cost::measure(&desktop, &mut engine, &background, SCREEN, SAMPLES)?;
            println!(
                "| {} | {width}×{height} | {:.1} | {:.1} | {:.1} |",
                theme.name,
                milliseconds(cost.without),
                milliseconds(cost.with),
                milliseconds(cost.with.saturating_sub(cost.without)),
            );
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
    if !case.solid {
        desktop.set_transparency(TransparencyMode::On)?;
    }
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
        let target = target(&mut pixmap, width as f32 / SCREEN.0);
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

/// Alterna due stati vicini e misura il passaggio dall'uno all'altro.
fn measure_updates(engine: &mut dyn Engine, (width, height): (u32, u32)) -> Outcome {
    let mut desktop = desktop(&themes::COSMIC, Path::new("."))?;
    desktop.set_transparency(TransparencyMode::On)?;
    let layers = || desktop.layers(SCREEN.0, SCREEN.1);
    let frame = Frame::new(desktop.theme(), layers(), engine);
    let still = frame.paint(&Interaction::default());
    let mut hover = Interaction::default();
    let tile = frame.rect(DARK).ok_or("riquadro assente")?;
    hover.handle(&frame, UiEvent::PointerMoved(tile.center()));
    let mut focus = Interaction::default();
    focus.handle(&frame, UiEvent::KeyPressed(Key::Tab));
    let mut moved = layers();
    cost::shift(&mut moved, SETTINGS, -8.0, 4.0);
    let moved = Frame::new(desktop.theme(), moved, engine).paint(&Interaction::default());
    let cases = [
        ("Puntatore su un riquadro", frame.paint(&hover)),
        ("Focus sul menu", frame.paint(&focus)),
        ("Spostamento di una finestra", moved),
    ];
    let mut icons = IconStore::new(desktop.theme().theme.folder);
    let background = wallpaper::load(themes::COSMIC.id, width, height)?;
    let mut retained = retained(&background, width as f32 / SCREEN.0);
    for (name, changed) in cases {
        retained.update(still.clone(), engine, &mut icons)?;
        let (mut times, mut pixels) = (Vec::new(), 0);
        for sample in 0..SAMPLES {
            let scene = if sample % 2 == 0 { &changed } else { &still };
            let scene = scene.clone();
            let started = Instant::now();
            let areas = retained.update(scene, engine, &mut icons)?;
            times.push(started.elapsed());
            pixels = areas.iter().map(|area| area.width * area.height).sum();
        }
        println!(
            "| {} | {width}×{height} | {name} | {:.1} | {:.1} | {:.1}% |",
            engine.name(),
            milliseconds(percentile(&mut times, 50)),
            milliseconds(percentile(&mut times, 95)),
            f64::from(pixels) * 100.0 / f64::from(width * height),
        );
    }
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
