//! Prove del desktop dimostrativo: usabilità, comportamento e aspetto.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nova_interaction::Operation;
use nova_theme::{Appearance, Mode, TextScale, Theme, themes};
use nova_ui_core::{Action, Frame, Interaction, Key, Point, Rect, UiEvent, WidgetId};
use nova_ui_prototype::cost::{self, TransparencyCost, TransparencyMode};
use nova_ui_prototype::desktop::*;
use nova_ui_prototype::engine::{Engine, Target};
use nova_ui_prototype::icons::IconStore;
use nova_ui_prototype::retained::Retained;
use nova_ui_prototype::skia::SkiaEngine;
use nova_ui_prototype::vello::VelloEngine;
use tiny_skia::Pixmap;

const WIDTH: f32 = 1536.0;
const HEIGHT: f32 = 864.0;

fn sample() -> Folder {
    Folder::fixed(
        "Progetti",
        &[
            ("documentazione", true),
            ("grafica", true),
            ("kernel", true),
            ("leggimi.md", false),
            ("schermata.png", false),
            ("rilascio.zip", false),
            ("un nome piuttosto lungo che occupa più righe.txt", false),
            ("dati.bin", false),
        ],
    )
}

fn frame(desktop: &Desktop, engine: &dyn Engine) -> Frame {
    Frame::new(desktop.theme(), desktop.layers(WIDTH, HEIGHT), engine)
}

/// Desktop guidato da eventi, come farebbe un compositore.
struct Session {
    desktop: Desktop,
    engine: VelloEngine,
    interaction: Interaction,
}

impl Session {
    fn new(theme: &Theme, folder: Folder) -> Self {
        Self {
            desktop: Desktop::new(theme.id, folder).unwrap(),
            engine: VelloEngine::new(true),
            interaction: Interaction::default(),
        }
    }

    fn send(&mut self, event: UiEvent) {
        let frame = frame(&self.desktop, &self.engine);
        if let Some(action) = self.interaction.handle(&frame, event) {
            self.desktop.apply(action).unwrap();
        }
    }

    fn click(&mut self, id: WidgetId) {
        let point = frame(&self.desktop, &self.engine)
            .rect(id)
            .unwrap()
            .center();
        self.send(UiEvent::PointerMoved(point));
        self.send(UiEvent::PointerPressed(point));
        self.send(UiEvent::PointerReleased(point));
    }
}

#[derive(Clone, Copy, Debug)]
enum Screen {
    Desktop,
    Interaction,
    Editing,
    Preview,
    ContextMenu,
}

impl Screen {
    fn open(self, desktop: &mut Desktop) {
        let entry = Subject::Entry(6);
        match self {
            Self::Desktop => {}
            Self::Interaction => {
                desktop.apply(Action::Activate(PAGE.item(1))).unwrap();
                // Il profilo personale allunga l'elenco.
                desktop.apply(Action::Activate(SINGLE_CLICK)).unwrap();
            }
            Self::Editing => desktop
                .perform(Operation::EditMode, Subject::Component(QUICK))
                .unwrap(),
            Self::Preview => desktop.perform(Operation::Preview, entry).unwrap(),
            Self::ContextMenu => {
                let corner = Point {
                    x: WIDTH - 2.0,
                    y: HEIGHT - 2.0,
                };
                desktop.show_context_menu(corner, entry);
            }
        }
    }
}

#[test]
fn every_screen_fits_with_both_candidates() {
    let engines: [Box<dyn Engine>; 2] = [
        Box::new(VelloEngine::new(true)),
        Box::new(SkiaEngine::new()),
    ];
    let screen = Rect::new(0.0, 0.0, WIDTH, HEIGHT);
    for engine in &engines {
        for theme in themes::ALL {
            for percent in [100, 125, 150, 200] {
                for (quick, screen_kind) in [
                    (true, Screen::Desktop),
                    (false, Screen::Desktop),
                    (false, Screen::Interaction),
                    (true, Screen::Interaction),
                    (true, Screen::Editing),
                    (false, Screen::Preview),
                    (true, Screen::ContextMenu),
                ] {
                    let mut desktop = Desktop::new(theme.id, sample()).unwrap();
                    let mut preferences = desktop.preferences();
                    preferences.text_scale = TextScale::from_percent(percent).unwrap();
                    desktop.set_preferences(preferences).unwrap();
                    if !quick {
                        desktop.apply(Action::Activate(QUICK_BUTTON)).unwrap();
                    }
                    screen_kind.open(&mut desktop);
                    let frame = frame(&desktop, engine.as_ref());
                    let context = format!(
                        "{} {percent}% {} {screen_kind:?} {quick}",
                        theme.name,
                        engine.name()
                    );
                    assert_eq!(frame.problems(), [], "{context}");
                    for layer in desktop.layers(WIDTH, HEIGHT) {
                        let rect = frame.rect(layer.id).unwrap();
                        let inside = rect.x >= screen.x
                            && rect.y >= screen.y
                            && rect.right() <= screen.right()
                            && rect.bottom() <= screen.bottom();
                        assert!(inside, "{context}: {} {rect:?}", layer.name);
                    }
                }
            }
        }
    }
}

#[test]
fn an_unreadable_folder_is_an_error_and_keeps_the_current_one() {
    let root = std::env::temp_dir().join(format!("nova-ui-persa-{}", std::process::id()));
    fs::create_dir_all(root.join("sparita")).unwrap();
    let folder = Folder::read(root.clone()).unwrap();
    fs::remove_dir_all(&root).unwrap();
    let mut desktop = Desktop::new(themes::PURE.id, folder).unwrap();
    assert!(desktop.apply(Action::Activate(ENTRY)).is_err());
    assert_eq!(desktop.visible_entries().count(), 1);
}

#[test]
fn settings_change_the_whole_desktop() {
    let mut session = Session::new(&themes::PURE, sample());
    session.click(THEME.item(2));
    assert_eq!(session.desktop.theme().theme.id, themes::DEEP_BLUE.id);
    session.click(DARK);
    assert_eq!(session.desktop.theme().theme.mode, Mode::Light);
    assert_eq!(session.desktop.preferences().appearance, Appearance::Light);
    assert_eq!(session.desktop.theme().theme.materials.window, 1.0);
    session.click(TRANSPARENCY.item(1));
    assert!(session.desktop.theme().theme.materials.window < 1.0);
    session.click(CONTRAST);
    assert!(session.desktop.theme().increased_contrast);
}

#[test]
fn the_cost_of_transparency_is_measured_not_assumed() {
    let mut session = Session::new(&themes::PURE, sample());
    let note = |session: &Session| {
        let frame = frame(&session.desktop, &session.engine);
        let nodes = frame.semantics(&session.interaction);
        let note = nodes
            .into_iter()
            .find(|node| node.name.starts_with("Rallenta"));
        note.unwrap().name
    };
    assert!(note(&session).contains("non è ancora stata misurata"));
    let background = Pixmap::new(480, 270).unwrap();
    let size = (WIDTH, HEIGHT);
    let measured = cost::measure(&session.desktop, &mut session.engine, &background, size, 3);
    assert!(measured.unwrap().without > Duration::ZERO);
    let slow = TransparencyCost {
        without: Duration::from_micros(8_300),
        with: Duration::from_micros(15_120),
    };
    session.desktop.set_transparency_cost(slow).unwrap();
    assert!(note(&session).contains("6,8 millisecondi in più per immagine, da 8,3 a 15,1"));
    // Auto è la modalità iniziale e segue la misura.
    assert!(!session.desktop.preferences().transparency);
    assert!(note(&session).ends_with("Auto la tiene spenta: il limite è 8,3."));
    let fast = TransparencyCost {
        without: Duration::from_micros(2_500),
        with: Duration::from_micros(4_900),
    };
    session.desktop.set_transparency_cost(fast).unwrap();
    assert!(session.desktop.preferences().transparency);
    // La scelta dell'utente prevale.
    session.click(TRANSPARENCY.item(2));
    assert!(!session.desktop.preferences().transparency);
    // Con il contrasto elevato la scelta non ha effetto, quindi non è disponibile.
    session.click(CONTRAST);
    session.click(TRANSPARENCY.item(1));
    assert!(!session.desktop.preferences().transparency);
}

#[test]
fn the_keyboard_is_enough() {
    let mut session = Session::new(&themes::COSMIC, sample());
    session.send(UiEvent::KeyPressed(Key::Tab));
    assert_eq!(session.interaction.focus(), Some(APPLICATIONS));
    session.send(UiEvent::KeyPressed(Key::Enter));
    // Il menu prende il focus, le frecce scorrono, Esc lo restituisce.
    session.send(UiEvent::KeyPressed(Key::Down));
    assert_eq!(session.interaction.focus(), Some(OPEN.item(1)));
    session.send(UiEvent::KeyPressed(Key::Escape));
    session.send(UiEvent::KeyPressed(Key::Tab));
    assert_eq!(session.interaction.focus(), Some(QUICK_BUTTON));
}

#[test]
fn missing_services_never_show_a_value() {
    let session = Session::new(&themes::PURE, sample());
    let frame = frame(&session.desktop, &session.engine);
    let nodes = frame.semantics(&session.interaction);
    let missing: Vec<_> = nodes
        .iter()
        .filter(|node| node.description.as_deref() == Some("Servizio assente"))
        .collect();
    assert_eq!(missing.len(), 7);
    for node in missing {
        assert!(node.disabled && node.value.is_none() && node.toggled.is_none());
    }
}

// --- Immagini di riferimento ---------------------------------------------------------

/// Fondo a fasce sfumate: mette alla prova vetro e ombre senza dipendere da una fotografia.
fn backdrop(theme: &Theme) -> Pixmap {
    let (from, to) = (theme.colors.accent, theme.contrast_backdrop);
    let mut pixmap = Pixmap::new(WIDTH as u32, HEIGHT as u32).unwrap();
    for (index, pixel) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let (x, y) = (index % WIDTH as usize, index / WIDTH as usize);
        let share = if (x + y) / 96 % 2 == 0 { 0.3 } else { 0.7 };
        let mix = |a: u8, b: u8| (f32::from(a) * share + f32::from(b) * (1.0 - share)) as u8;
        pixel.copy_from_slice(&[mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b), 255]);
    }
    pixmap
}

fn with_transparency(theme: &Theme, transparency: bool) -> Desktop {
    let mut desktop = Desktop::new(theme.id, sample()).unwrap();
    if transparency {
        desktop.set_transparency(TransparencyMode::On).unwrap();
    }
    desktop
}

fn draw(theme: &Theme, transparency: bool, engine: &mut dyn Engine) -> Pixmap {
    let mut desktop = with_transparency(theme, transparency);
    desktop
        .perform(Operation::Select, Subject::Entry(1))
        .unwrap();
    let mut interaction = Interaction::default();
    let frame = frame(&desktop, engine);
    // Il focus da tastiera fa parte dell'aspetto da controllare.
    interaction.handle(&frame, UiEvent::KeyPressed(Key::Tab));
    let scene = frame.paint(&interaction);
    let mut pixmap = backdrop(theme);
    let mut icons = IconStore::new(theme.folder);
    let target = Target {
        frame: &mut pixmap,
        scale: 1.0,
        origin: (0, 0),
    };
    engine.render(&scene, target, &mut icons).unwrap();
    pixmap
}

/// Differenza media per canale e quota di pixel con uno scarto oltre 24 su 255.
fn compare(first: &Pixmap, second: &Pixmap) -> (f64, f64) {
    assert_eq!(
        (first.width(), first.height()),
        (second.width(), second.height())
    );
    let (mut sum, mut different) = (0_u64, 0_u64);
    let pairs = first
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(second.data().as_chunks::<4>().0.iter());
    for (a, b) in pairs {
        let gaps = [0, 1, 2].map(|channel| u64::from(a[channel].abs_diff(b[channel])));
        sum += gaps.iter().sum::<u64>();
        different += u64::from(gaps.iter().any(|gap| *gap > 24));
    }
    let pixels = (first.data().len() / 4) as f64;
    (sum as f64 / (pixels * 3.0), different as f64 / pixels)
}

fn reference(theme: &Theme, transparency: bool) -> PathBuf {
    let suffix = if transparency { "-trasparenza" } else { "" };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/riferimenti")
        .join(format!("{}{suffix}.png", theme.id.0))
}

/// Con `NOVA_AGGIORNA_RIFERIMENTI=1` riscrive le immagini: vanno guardate prima del commit.
#[test]
fn screens_match_the_references() {
    let update = std::env::var_os("NOVA_AGGIORNA_RIFERIMENTI").is_some();
    let cases = themes::ALL
        .iter()
        .flat_map(|theme| [(theme, false), (theme, true)]);
    for (theme, transparency) in cases {
        let path = reference(theme, transparency);
        let name = path.file_name().unwrap().display();
        let first = draw(theme, transparency, &mut VelloEngine::new(true));
        if update {
            first.save_png(&path).unwrap();
        }
        let expected = Pixmap::load_png(&path).unwrap();
        let (mean, different) = compare(&first, &expected);
        println!("{name}: riferimento {mean:.3} {different:.5}");
        assert!(
            mean < 0.1 && different < 0.0005,
            "{name}: {mean} {different}"
        );
        // Il secondo candidato può differire solo nei contorni e nei caratteri.
        let second = draw(theme, transparency, &mut SkiaEngine::new());
        let (mean, different) = compare(&second, &expected);
        println!("{name}: fra i candidati {mean:.3} {different:.5}");
        assert!(mean < 1.5 && different < 0.03, "{name}: {mean} {different}");
    }
}

#[test]
fn partial_redraws_match_full_ones() {
    let engines: [Box<dyn Engine>; 2] = [
        Box::new(VelloEngine::new(true)),
        Box::new(SkiaEngine::new()),
    ];
    for mut engine in engines {
        let theme = &themes::COSMIC;
        // Il vetro è il caso difficile: dipende da ciò che ha sotto.
        let mut desktop = with_transparency(theme, true);
        let mut icons = IconStore::new(theme.folder);
        let mut interaction = Interaction::default();
        let mut retained = Retained::new(backdrop(theme), 1.0);
        let tile = frame(&desktop, engine.as_ref()).rect(DARK).unwrap();
        let steps: [(&str, UiEvent); 5] = [
            ("avvio", UiEvent::PointerMoved(Rect::default().center())),
            ("puntatore", UiEvent::PointerMoved(tile.center())),
            ("focus", UiEvent::KeyPressed(Key::Tab)),
            ("menu", UiEvent::KeyPressed(Key::Enter)),
            ("chiusura", UiEvent::KeyPressed(Key::Escape)),
        ];
        for (step, event) in steps {
            let before = frame(&desktop, engine.as_ref());
            if let Some(action) = interaction.handle(&before, event) {
                desktop.apply(action).unwrap();
            }
            let after = frame(&desktop, engine.as_ref());
            interaction.sync(&after);
            // Il fondo cambia insieme al menu: il vetro sopra deve seguirlo.
            let scene = after.paint(&interaction);
            let mut full = backdrop(theme);
            let target = Target {
                frame: &mut full,
                scale: 1.0,
                origin: (0, 0),
            };
            engine.render(&scene, target, &mut icons).unwrap();
            let areas = retained.update(scene, engine.as_mut(), &mut icons).unwrap();
            if step != "avvio" {
                let pixels: u32 = areas.iter().map(|area| area.width * area.height).sum();
                assert!(pixels > 0 && pixels < 1536 * 864 / 5, "{step}: {areas:?}");
            }
            // Un contorno curvo può arrotondarsi diversamente in qualche pixel isolato.
            let pairs = full.data().iter().zip(retained.frame().data());
            let gaps: Vec<u8> = pairs.map(|(a, b)| a.abs_diff(*b)).collect();
            let evident = gaps.iter().filter(|gap| **gap > 2).count();
            let widest = gaps.iter().max().unwrap();
            assert!(
                evident <= 8 && *widest <= 16,
                "{} {step}: {evident} {widest}",
                engine.name()
            );
        }
    }
}
