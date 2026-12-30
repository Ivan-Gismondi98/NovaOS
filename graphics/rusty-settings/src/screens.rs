//! Pagina degli schermi e del loro spegnimento.

use nova_preferences::{Energy, Preferences};
use nova_ui::ScreenInfo;
use nova_ui::core::{Node, TextRole};
use nova_ui::theme::ResolvedTheme;

use crate::Settings;
use crate::pages::{ENERGY, SLEEP, ZOOM, caption, choice, fact, group, heading, reset};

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

/// Che cosa cambia davvero con un profilo.
fn describe(energy: Energy) -> &'static str {
    match energy {
        Energy::Balanced => {
            "Le attività in secondo piano, come le copie di sicurezza, lasciano il passo alle applicazioni e usano i processori liberi."
        }
        Energy::Performance => {
            "Quando i processori sono tutti occupati, le attività in secondo piano cedono quasi tutto il tempo alle applicazioni."
        }
        Energy::Efficiency => {
            "Le attività in secondo piano usano al massimo un quarto dei processori, e possono richiedere più tempo. La trasparenza automatica è spenta."
        }
        Energy::Gaming => {
            "Quando i processori sono tutti occupati, l'applicazione in uso riceve quattro volte il tempo di ognuna delle altre."
        }
        Energy::Creative => {
            "Quando i processori sono tutti occupati, un'applicazione che esegue più lavori insieme, come un rendering, riceve fino a quattro volte il tempo di una che ne esegue uno, anche se non è in uso."
        }
        Energy::Development => {
            "Quando i processori sono tutti occupati, i programmi avviati da un'applicazione, come una compilazione, la rallentano molto meno. Se c'è posto li usano tutti."
        }
    }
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
            group([
                choice(&ENERGY, preferences, theme, width),
                caption(describe(preferences.energy)),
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
