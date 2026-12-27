//! Pagina degli schermi e del loro spegnimento.

use nova_preferences::Preferences;
use nova_ui::ScreenInfo;
use nova_ui::core::{Node, TextRole};
use nova_ui::theme::ResolvedTheme;

use crate::Settings;
use crate::pages::{SLEEP, ZOOM, caption, choice, fact, group, heading, reset};

/// Immagini al secondo, intere se lo schermo ne dichiara un numero quasi intero.
fn refresh(thousandths: u32) -> String {
    let hundredths = thousandths.div_ceil(10);
    match (hundredths / 100, hundredths % 100) {
        (0, 0) => "Non dichiarata".into(),
        (whole, 0) => format!("{whole} Hz"),
        (whole, rest) => format!("{whole},{rest:02} Hz"),
    }
}

fn screen(screen: &ScreenInfo) -> Node {
    let (width, height) = (screen.size.width(), screen.size.height());
    group([
        heading(&format!("Schermo {}", u32::from(screen.index) + 1)),
        fact("Risoluzione", &format!("{width} × {height}")),
        fact("Frequenza", &refresh(screen.refresh)),
        fact("Ingrandimento", &format!("{}%", screen.scale.percent())),
    ])
}

impl Settings {
    pub(crate) fn show_screens(
        &self,
        preferences: &Preferences,
        theme: &ResolvedTheme,
        width: f32,
    ) -> Vec<Node> {
        let mut nodes: Vec<Node> = self.screens.iter().map(screen).collect();
        if nodes.is_empty() {
            nodes.push(Node::paragraph(
                "Le caratteristiche degli schermi non sono disponibili.",
                TextRole::Body,
            ));
        } else {
            nodes.push(caption(
                "Risoluzione e frequenza sono quelle indicate da ogni schermo. Non si possono ancora cambiare.",
            ));
        }
        nodes.extend([
            group([
                choice(&ZOOM, preferences, theme, width),
                caption("Ingrandisce anche icone e finestre. Su uno schermo piccolo si ferma prima, per lasciare posto."),
            ]),
            group([
                choice(&SLEEP, preferences, theme, width),
                caption(
                    "Le applicazioni continuano a lavorare. Il primo tasto o movimento riaccende lo schermo e non fa altro.",
                ),
            ]),
            reset(),
        ]);
        nodes
    }
}

#[cfg(test)]
mod tests {
    use super::refresh;

    #[test]
    fn refresh_rates_are_readable() {
        assert_eq!(refresh(0), "Non dichiarata");
        assert_eq!(refresh(60_000), "60 Hz");
        assert_eq!(refresh(74_998), "75 Hz");
        assert_eq!(refresh(59_940), "59,94 Hz");
    }
}
