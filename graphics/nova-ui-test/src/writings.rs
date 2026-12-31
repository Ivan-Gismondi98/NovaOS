//! Testi in cinese, giapponese e coreano, con i caratteri installati a parte. Lo scenario `scritture` di `cargo nova`
//! confronta la finestra con quella disegnata su Linux dagli stessi file.

use nova_preferences::Preferences;
use nova_ui::Application;
use nova_ui::core::{Action, Layer, Length, Node, Rect, Surface, TextEdit, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::choices;

pub const TITLE: &str = "Scritture";
/// Aspetto dell'utente di prova. Lo scrive `tools/nova-dev`, `writings.rs`: vanno cambiati insieme.
pub const PREFERENCES: &str = "aspetto = scuro\ntema-scuro = cosmic\ntrasparenza = spenta\n";

/// Lingua e testo: più righe, con segni che non possono stare all'inizio o alla fine di una riga, parole italiane e
/// ideogrammi che ogni paese disegna a modo suo.
const TEXTS: [(&str, &str); 4] = [
    (
        "日本語",
        "すべての人間は、生まれながらにして自由であり、かつ、尊厳と権利とについて平等である。人間は、理性と良心とを授けられており、互いに同胞の精神をもって行動しなければならない（世界人権宣言、第1条）。",
    ),
    (
        "简体中文",
        "人人生而自由，在尊严和权利上一律平等。他们赋有理性和良心，并应以兄弟关系的精神相对待（《世界人权宣言》第一条，1948 年 12 月 10 日，NOVA OS）。",
    ),
    (
        "繁體中文 ㄓㄨㄧㄣ",
        "人人生而自由，在尊嚴和權利上一律平等。他們賦有理性和良心，並應以兄弟關係的精神相對待。直接、骨頭、返還。ㄓㄨˋ",
    ),
    (
        "한국어",
        "모든 인간은 태어날 때부터 자유로우며 그 존엄과 권리에 있어 동등하다. 인간은 천부적으로 이성과 양심을 부여받았으며 서로 형제애의 정신으로 행동하여야 한다.",
    ),
];
const WINDOW: WidgetId = WidgetId::new("finestra");
const FIELD: WidgetId = WidgetId::new("campo");

pub struct Writings {
    field: TextEdit,
}

impl Default for Writings {
    fn default() -> Self {
        Self {
            field: TextEdit::with_text("東京 → 서울 → 北京"),
        }
    }
}

impl Application for Writings {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let mut nodes = Vec::new();
        for (language, text) in TEXTS {
            nodes.push(Node::text(language, TextRole::Heading));
            nodes.push(Node::paragraph(text, TextRole::Body));
        }
        nodes.push(Node::field(FIELD, "旅行 / 여행", "", &self.field));
        let content = Node::column(nodes)
            .padding(base::SPACE_4)
            .gap(base::SPACE_2)
            .width(Length::Fill)
            .surface(Surface::Panel);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, TITLE, area, content)]
    }

    fn act(&mut self, _: Action) {}
}

/// Preferenze di [`PREFERENCES`].
pub fn preferences() -> Preferences {
    Preferences::default()
        .changed(PREFERENCES)
        .unwrap_or_default()
}

/// La finestra attesa: rosso, verde, blu e opacità di ogni pixel. `fonts` sono i file installati, in ordine alfabetico di
/// pacchetto.
pub fn picture(fonts: Vec<&'static [u8]>) -> crate::script::Outcome<Vec<u8>> {
    use nova_display_protocol::{Configuration, EventKind, Scale, Size};

    let mut view = nova_ui::View::new(true)?;
    for font in fonts {
        if !view.add_font(font) {
            return Err("caratteri non leggibili".into());
        }
    }
    let mut app = Writings::default();
    let (_, appearance) = choices::theme(&preferences())?;
    let size = Size::new(crate::SIZE.0, crate::SIZE.1).ok_or("dimensioni")?;
    for event in [
        EventKind::Styled(appearance),
        EventKind::Configured(Configuration {
            number: 1,
            size,
            scale: Scale::NORMAL,
        }),
        EventKind::Focused(true),
    ] {
        view.handle(&mut app, event);
    }
    view.draw(&app)?;
    Ok(view.image().ok_or("immagine assente")?.frame().to_vec())
}
