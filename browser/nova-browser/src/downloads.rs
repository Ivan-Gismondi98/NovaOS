//! File che i siti danno da salvare. Il motore li legge, l'utente dice se li vuole e dove: il browser non vede le sue cartelle.

use std::time::{Duration, Instant};

use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::base;

use crate::browser::plain;
use crate::shield::warn_file;
use crate::view::{CANCEL, dialog};

pub const SAVE: WidgetId = WidgetId::new("browser.salva-file");
/// Interrompe lo scaricamento, o chiude il suo esito.
pub const STOP: WidgetId = WidgetId::new("browser.ferma-file");
/// Chiede di nuovo dove salvare un file già arrivato.
pub const PLACE: WidgetId = WidgetId::new("browser.posto-file");
const PANEL: WidgetId = WidgetId::new("browser.file");

/// Il limite della finestra con cui si salva.
pub(crate) const MAX_FILE: u64 = 64 << 20;
/// Lettere del nome proposto.
const MAX_NAME: usize = 100;
/// Per quanto si ignorano i file di un sito di cui se n'è appena rifiutato uno: può riproporlo senza fine.
const QUIET: Duration = Duration::from_secs(10);
/// Per quanto si legge che il file è salvato.
const SHOWN: Duration = Duration::from_secs(6);
/// Dimensioni del riquadro, in punti.
const WIDTH: f32 = 340.0;

/// Chi chiede all'utente dove salvare un file.
pub trait Keeper {
    /// Apre la finestra di sistema. L'errore è per l'utente.
    fn ask(&mut self, name: &str, content: &[u8]) -> Result<(), &'static str>;
    /// Il nome del file salvato, o niente se l'utente ha rinunciato. Assente finché non decide.
    fn answer(&mut self) -> Option<Option<String>>;
    /// Da attendere insieme agli eventi della finestra.
    #[cfg(target_os = "nova")]
    fn handle(&self) -> Option<&nova_rt::ipc::Handle>;
}

pub(crate) enum Stage {
    /// L'utente non ha ancora detto se lo vuole.
    Asked,
    Arriving,
    /// La finestra di sistema è aperta.
    Placing,
    /// È arrivato, e la finestra non si è aperta.
    Kept(&'static str),
    /// Il nome con cui è salvato.
    Saved(String, Instant),
    Broken,
}

pub(crate) struct Download {
    /// Il motore che lo legge, e come lo chiama.
    pub(crate) number: (u32, u32),
    host: String,
    pub(crate) name: String,
    length: Option<u64>,
    pub(crate) content: Vec<u8>,
    pub(crate) stage: Stage,
}

/// Uno alla volta.
#[derive(Default)]
pub(crate) struct Downloads {
    pub(crate) keeper: Option<Box<dyn Keeper>>,
    pub(crate) current: Option<Download>,
    refused: Option<(String, Instant)>,
}

/// Che cosa fare di un file proposto.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reception {
    Asked,
    /// Senza dirlo.
    Ignored,
    Refused(&'static str),
}

impl Downloads {
    pub(crate) fn receive(
        &mut self,
        number: (u32, u32),
        host: &str,
        name: &str,
        length: Option<u64>,
    ) -> Reception {
        let host = plain(host);
        let is_quiet =
            |(refused, start): &(String, Instant)| *refused == host && start.elapsed() < QUIET;
        if self.keeper.is_none() || self.refused.as_ref().is_some_and(is_quiet) {
            return Reception::Ignored;
        }
        if self.is_busy() {
            return Reception::Refused(
                "Si scarica un file alla volta. Riprova quando il primo è finito.",
            );
        }
        if length.is_some_and(|length| length > MAX_FILE) {
            return Reception::Refused(TOO_LONG);
        }
        self.current = Some(Download {
            number,
            name: tidy(name),
            host,
            length,
            content: Vec::new(),
            stage: Stage::Asked,
        });
        Reception::Asked
    }

    fn is_busy(&self) -> bool {
        let current = self.current.as_ref();
        current.is_some_and(|current| !matches!(current.stage, Stage::Saved(..) | Stage::Broken))
    }

    pub(crate) fn asked(&self) -> Option<&Download> {
        let current = self.current.as_ref();
        current.filter(|current| matches!(current.stage, Stage::Asked))
    }

    /// L'utente non lo vuole, o non lo vuole più. Restituisce il numero da dire al motore, se lo sta ancora leggendo.
    pub(crate) fn drop_current(&mut self) -> Option<(u32, u32)> {
        let current = self.current.take()?;
        if let Stage::Asked = current.stage {
            self.refused = Some((current.host, Instant::now()));
        }
        matches!(current.stage, Stage::Asked | Stage::Arriving).then_some(current.number)
    }

    /// Falso se il file è troppo lungo.
    pub(crate) fn add(&mut self, number: (u32, u32), piece: &[u8]) -> bool {
        let Some(current) = &mut self.current else {
            return true;
        };
        if current.number != number || !matches!(current.stage, Stage::Arriving) {
            return true;
        }
        current.content.extend_from_slice(piece);
        current.content.len() as u64 <= MAX_FILE
    }

    /// Il motore ha finito.
    pub(crate) fn finish(&mut self, number: (u32, u32), is_complete: bool) {
        let current = self.current.as_mut();
        let Some(current) = current
            .filter(|current| current.number == number && matches!(current.stage, Stage::Arriving))
        else {
            return;
        };
        if is_complete {
            self.place();
        } else {
            current.content = Vec::new();
            current.stage = Stage::Broken;
        }
    }

    /// Il motore da cui arriva un file.
    pub(crate) fn engine(&self) -> Option<u32> {
        self.current.as_ref().map(|current| current.number.0)
    }

    /// Il motore non c'è più.
    pub(crate) fn lose(&mut self, engine: u32) {
        if self.engine() != Some(engine) {
            return;
        }
        match &mut self.current {
            Some(current) if matches!(current.stage, Stage::Arriving) => {
                current.content = Vec::new();
                current.stage = Stage::Broken;
            }
            Some(current) if matches!(current.stage, Stage::Asked) => self.current = None,
            _ => {}
        }
    }

    /// Chiede dove salvarlo.
    pub(crate) fn place(&mut self) {
        if let (Some(current), Some(keeper)) = (&mut self.current, &mut self.keeper) {
            current.stage = match keeper.ask(&current.name, &current.content) {
                Ok(()) => Stage::Placing,
                Err(reason) => Stage::Kept(reason),
            };
        }
    }

    /// Vero se è cambiato qualcosa.
    pub(crate) fn work(&mut self) -> bool {
        let Some(current) = &mut self.current else {
            return false;
        };
        match &current.stage {
            Stage::Placing => match self.keeper.as_mut().and_then(|keeper| keeper.answer()) {
                None => false,
                Some(Some(name)) => {
                    current.content = Vec::new();
                    current.stage = Stage::Saved(name, Instant::now());
                    true
                }
                Some(None) => {
                    self.current = None;
                    true
                }
            },
            Stage::Saved(_, start) if start.elapsed() > SHOWN => {
                self.current = None;
                true
            }
            _ => false,
        }
    }
}

pub(crate) const TOO_LONG: &str =
    "Questo file supera i 64 MB, e NOVA Browser non può ancora salvarne di così grandi.";

/// Un nome che si può proporre: quello di un sito può contenere una cartella, o fingere un'altra estensione.
fn tidy(name: &str) -> String {
    let name = plain(name);
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name
        .chars()
        .map(|letter| {
            if "<>:\"|?*".contains(letter) {
                '_'
            } else {
                letter
            }
        })
        .collect();
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        return "file".into();
    }
    let count = name.chars().count();
    if count <= MAX_NAME {
        return name.into();
    }
    // Si accorcia la prima parte: l'estensione dice che cos'è.
    let (start, end) = name
        .rsplit_once('.')
        .filter(|(_, end)| end.chars().count() < 12)
        .unwrap_or((name, ""));
    let room = MAX_NAME - end.chars().count() - 1;
    let start: String = start.chars().take(room).collect();
    format!("{start}.{end}").trim_end_matches('.').into()
}

pub(crate) fn show_question(download: &Download, width: f32) -> Layer {
    let length = download
        .length
        .map_or_else(String::new, |length| format!(", {}", size(length)));
    let host = if download.host.is_empty() {
        "Un sito"
    } else {
        &download.host
    };
    let mut nodes = vec![
        Node::paragraph(format!("{host} vuole darti questo file:"), TextRole::Body),
        Node::paragraph(format!("{}{length}", download.name), TextRole::Label),
    ];
    let warning = warn_file(&download.name);
    if let Some((text, _)) = warning {
        nodes.push(Node::paragraph(text, TextRole::Body));
    }
    nodes.push(Node::paragraph(
        "Scaricalo solo se te lo aspettavi. Alla fine scegli dove salvarlo.",
        TextRole::Caption,
    ));
    let (cancel, save) = if let Some((_, true)) = warning {
        (ButtonStyle::Primary, ButtonStyle::Secondary)
    } else {
        (ButtonStyle::Secondary, ButtonStyle::Primary)
    };
    dialog(
        "Scaricare il file?",
        nodes,
        vec![
            Node::button(CANCEL, "Annulla", cancel),
            Node::button(SAVE, "Scarica", save),
        ],
        width,
    )
}

/// Riquadro in basso a destra, sopra alla pagina, che si può continuare a usare.
pub(crate) fn show_state(
    download: &Download,
    width: f32,
    height: f32,
    scale: f32,
) -> Option<Layer> {
    let own_width = (WIDTH * scale).min(width - 2.0 * base::SPACE_4);
    let mut lines = 2.0;
    let (text, button) = match &download.stage {
        Stage::Asked => return None,
        Stage::Arriving => {
            let arrived = size(download.content.len() as u64);
            let text = match download.length {
                Some(length) => format!("{arrived} di {}", size(length)),
                None => arrived,
            };
            (text, None)
        }
        Stage::Placing => ("Scegli dove salvarlo".into(), None),
        Stage::Kept(reason) => {
            lines = 5.0;
            (
                (*reason).into(),
                Some(Node::button(PLACE, "Salva…", ButtonStyle::Primary)),
            )
        }
        Stage::Saved(name, _) => (format!("Salvato come «{}»", plain(name)), None),
        Stage::Broken => ("Lo scaricamento si è interrotto".into(), None),
    };
    let stop = match download.stage {
        Stage::Arriving => "Interrompi lo scaricamento",
        _ => "Chiudi",
    };
    let mut head = vec![
        Node::icon("download", 20.0 * scale),
        Node::text(download.name.clone(), TextRole::Label).width(Length::Fill),
    ];
    if !matches!(download.stage, Stage::Placing) {
        head.push(Node::icon_button(STOP, "close", stop));
    }
    let row = Node::row(head)
        .gap(base::SPACE_2)
        .align(Align::Center)
        .width(Length::Fill);
    let mut nodes = vec![row, Node::paragraph(text, TextRole::Caption)];
    nodes.extend(button);
    let own_height = (lines * base::SIZE_CONTROL * scale + 2.0 * base::SPACE_3).min(height);
    let area = Rect::new(
        width - own_width - base::SPACE_4,
        height - own_height - base::SPACE_4,
        own_width,
        own_height,
    );
    let root = Node::column(nodes)
        .padding(base::SPACE_3)
        .gap(base::SPACE_1)
        .surface(Surface::Panel);
    Some(Layer::new(PANEL, "Scaricamento", area, root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_folder_or_hide_their_kind() {
        for (name, expected) in [
            ("conto.pdf", "conto.pdf"),
            ("../../etc/passwd", "passwd"),
            ("C:\\doc\\a.txt", "a.txt"),
            (".bashrc", "bashrc"),
            ("", "file"),
            ("..", "file"),
            ("a\u{202e}fdp.exe", "afdp.exe"),
            ("due\nrighe.txt", "due righe.txt"),
            ("a:b?.txt", "a_b_.txt"),
        ] {
            assert_eq!(tidy(name), expected);
        }
        let long = tidy(&format!("{}.tar", "è".repeat(300)));
        assert_eq!(long.chars().count(), MAX_NAME);
        assert!(long.ends_with("è.tar"));
        assert_eq!(tidy(&"a".repeat(300)).chars().count(), MAX_NAME - 1);
    }
}
