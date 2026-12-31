//! Titoli delle finestre che il servizio grafico non sa scrivere.
//!
//! Il servizio ha solo i caratteri dell'interfaccia. Quelli cinesi, giapponesi e coreani li installa l'utente e
//! appartengono alla sessione: la scrivania, che li riceve, disegna i titoli che li usano e glieli consegna.

use nova_display_protocol::{MAX_TITLE_IMAGE, OpenWindow, Scale, Title, TitleImage};
use nova_renderer::{NoIcons, Target, VelloEngine};
use nova_ui::core::{Command, Scene, fit, has_east_asian};
use nova_ui::theme::{Color, TextStyle};

/// Pixel di larghezza, al massimo.
const MAX_WIDTH: usize = 2048;

/// Da che cosa dipende l'immagine di un titolo.
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    number: u64,
    title: Title,
    scale: Scale,
    style: TextStyle,
}

/// Ricorda i titoli già consegnati.
pub struct Titles {
    fonts: Vec<&'static [u8]>,
    is_portable: bool,
    /// Assente finché nessun titolo ne ha bisogno.
    engine: Option<VelloEngine>,
    drawn: Vec<Drawn>,
}

impl Titles {
    /// `fonts` sono i caratteri installati a parte: senza non si disegna nulla. `is_portable` è quello di
    /// [`nova_ui::View::new`].
    #[must_use]
    pub fn new(fonts: Vec<&'static [u8]>, is_portable: bool) -> Self {
        Self {
            fonts,
            is_portable,
            engine: None,
            drawn: Vec::new(),
        }
    }

    /// Il servizio grafico è un altro, e non ne ha nessuno.
    pub fn forget(&mut self) {
        self.drawn.clear();
    }

    /// Titoli da consegnare, ognuno con la sua immagine. `style` è quello dei titoli.
    pub fn draw(&mut self, windows: &[OpenWindow], style: TextStyle) -> Vec<(TitleImage, Vec<u8>)> {
        if self.fonts.is_empty() {
            return Vec::new();
        }
        let wanted = windows
            .iter()
            .filter(|window| has_east_asian(window.title.as_str()));
        let wanted: Vec<Drawn> = wanted
            .map(|window| Drawn {
                number: window.number,
                title: window.title,
                scale: window.scale,
                style,
            })
            .collect();
        let new = wanted.iter().filter(|title| !self.drawn.contains(title));
        let new: Vec<Drawn> = new.copied().collect();
        self.drawn = wanted;
        new.iter().filter_map(|title| self.paint(title)).collect()
    }

    /// `None` se non si può disegnare: il servizio mostra il titolo come può.
    fn paint(&mut self, title: &Drawn) -> Option<(TitleImage, Vec<u8>)> {
        let engine = self.engine.get_or_insert_with(|| {
            let mut engine = VelloEngine::new(self.is_portable);
            for font in &self.fonts {
                engine.add_font(font);
            }
            engine
        });
        let scale = f32::from(title.scale.percent()) / 100.0;
        let style = TextStyle {
            size: title.style.size * scale,
            line_height: title.style.line_height * scale,
            ..title.style
        };
        let height = style.line_height.ceil() as usize;
        let maximum = MAX_WIDTH.min(MAX_TITLE_IMAGE / height.max(1));
        let text = fit(engine, title.title.as_str(), style, maximum as f32);
        let width =
            (nova_ui::core::TextMeasurer::width(engine, &text, style).ceil() as usize).min(maximum);
        let image = TitleImage {
            number: title.number,
            title: title.title,
            scale: title.scale,
            width: width.try_into().ok()?,
            height: height.try_into().ok()?,
        };
        if image.length() == 0 {
            return None;
        }
        let mut pixels = vec![0; image.length() * 4];
        let scene = Scene {
            commands: vec![Command::Text {
                text,
                x: 0.0,
                y: 0.0,
                style,
                color: Color::WHITE,
            }],
        };
        let target = Target {
            data: &mut pixels,
            width: width as u32,
            height: height as u32,
            scale: 1.0,
            origin: (0, 0),
        };
        engine.draw(&scene, target, &mut NoIcons).ok()?;
        // Conta solo l'opacità: il colore lo sceglie il servizio.
        Some((image, pixels.into_iter().skip(3).step_by(4).collect()))
    }
}
