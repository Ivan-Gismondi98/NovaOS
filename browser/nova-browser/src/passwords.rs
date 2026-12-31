//! Password di `RustyVault` in una pagina.
//!
//! L'archivio il browser non lo vede: chiede alla finestra di sistema una voce per il sito della pagina, e l'utente la
//! sceglie lì. Poi la mette lui nel campo che ha davanti, con un pulsante: nulla si scrive né si invia da solo. Se la
//! pagina passa a un altro sito, o dopo un minuto, il browser la dimentica.

use std::time::{Duration, Instant};

use nova_passwords::Origin;
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::base;
use zeroize::Zeroizing;

const PANEL: WidgetId = WidgetId::new("browser.password");
/// Chiede una password per la pagina.
pub const ASK_PASSWORD: WidgetId = WidgetId::new("browser.chiedi-password");
pub const PUT_USER: WidgetId = WidgetId::new("browser.metti-utente");
pub const PUT_PASSWORD: WidgetId = WidgetId::new("browser.metti-password");
pub const FORGET_PASSWORD: WidgetId = WidgetId::new("browser.dimentica-password");

/// Per quanto il browser la tiene.
const KEPT: Duration = Duration::from_secs(60);
const WIDTH: f32 = 440.0;
/// Altezza della riga di testo.
const LINE: f32 = 20.0;

pub type Secret = Zeroizing<String>;

/// Chi chiede all'utente una password dell'archivio.
pub trait Vault {
    /// Apre la finestra di sistema per il sito `origin`, come `https://esempio.it`. L'errore è per l'utente.
    fn ask(&mut self, origin: &str) -> Result<(), &'static str>;
    /// Nome utente e password della voce scelta, o niente se l'utente ha rinunciato. Assente finché non decide.
    fn answer(&mut self) -> Option<Option<(Secret, Secret)>>;
    /// Da attendere insieme agli eventi della finestra.
    #[cfg(target_os = "nova")]
    fn handle(&self) -> Option<&nova_rt::ipc::Handle>;
}

/// Una voce scelta per una pagina.
pub(crate) struct Offer {
    pub(crate) tab: u32,
    pub(crate) origin: Origin,
    pub(crate) user: Secret,
    pub(crate) password: Secret,
    given: Instant,
}

/// Una alla volta.
#[derive(Default)]
pub(crate) struct Passwords {
    pub(crate) vault: Option<Box<dyn Vault>>,
    /// Scheda e sito per cui la finestra di sistema è aperta.
    asked: Option<(u32, Origin)>,
    pub(crate) offer: Option<Offer>,
}

impl Passwords {
    pub(crate) fn is_asking(&self) -> bool {
        self.asked.is_some()
    }

    pub(crate) fn ask(&mut self, tab: u32, origin: Origin) -> Result<(), &'static str> {
        if let Some(vault) = self.vault.as_mut().filter(|_| self.asked.is_none()) {
            self.offer = None;
            vault.ask(&origin.to_string())?;
            self.asked = Some((tab, origin));
        }
        Ok(())
    }

    /// Ascolta la finestra di sistema e dimentica ciò che non serve più. `origin` dice il sito di una scheda, se c'è.
    /// Vero se qualcosa è cambiato.
    pub(crate) fn work(&mut self, origin: impl Fn(u32) -> Option<Origin>) -> bool {
        let mut has_changed = false;
        if let Some((tab, asked)) = &self.asked
            && let Some(vault) = &mut self.vault
            && let Some(answer) = vault.answer()
        {
            self.offer = answer.map(|(user, password)| Offer {
                tab: *tab,
                origin: asked.clone(),
                user,
                password,
                given: Instant::now(),
            });
            self.asked = None;
            has_changed = true;
        }
        let forgotten = self.offer.take_if(|offer| {
            offer.given.elapsed() > KEPT || origin(offer.tab).as_ref() != Some(&offer.origin)
        });
        has_changed || forgotten.is_some()
    }
}

/// Riquadro in alto a destra, sopra alla pagina.
pub(crate) fn show(offer: &Offer, top: f32, width: f32, scale: f32) -> Layer {
    let own_width = (WIDTH * scale).min(width - 2.0 * base::SPACE_4);
    let button = |id, label: &str, text: &Secret| {
        Node::button(id, label, ButtonStyle::Secondary)
            .disabled(text.is_empty())
            .width(Length::Fill)
    };
    let root = Node::column([
        Node::text("Clicca un campo della pagina, poi:", TextRole::Label),
        Node::row([
            button(PUT_USER, "Metti il nome", &offer.user),
            button(PUT_PASSWORD, "Metti la password", &offer.password),
            Node::icon_button(FORGET_PASSWORD, "close", "Dimentica la password"),
        ])
        .gap(base::SPACE_2)
        .align(Align::Center)
        .width(Length::Fill),
    ])
    .padding(base::SPACE_2)
    .gap(base::SPACE_1)
    .width(Length::Fill)
    .surface(Surface::Panel);
    let area = Rect::new(
        width - own_width - base::SPACE_4,
        top + base::SPACE_2,
        own_width,
        (base::SIZE_CONTROL + LINE) * scale.max(1.0) + base::SPACE_1 + 2.0 * base::SPACE_2,
    );
    let mut layer = Layer::new(PANEL, "Password per la pagina", area, root);
    layer.modality = Modality::None;
    layer
}
