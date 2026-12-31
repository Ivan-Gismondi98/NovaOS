//! Ciò che può fare soltanto la scrivania: superfici fisse sopra alle finestre, spazio riservato, elenco delle
//! finestre aperte.

use crate::message::split;
use crate::{Cargo, Message, Scale, Title, word};

/// Dove sta una superficie della scrivania, sul primo schermo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Lungo tutto il lato superiore: conta solo l'altezza.
    Top,
    /// Al centro del lato inferiore.
    Bottom,
    /// Sul lato sinistro, a partire dallo spazio riservato in alto.
    Left,
    /// Con l'angolo in questo punto, o più dentro se uscirebbe dallo schermo. Riceve la tastiera appena compare, e
    /// la perde quando l'utente preme altrove.
    Menu { x: u16, y: u16 },
    /// Una scritta che accompagna altro, con l'angolo in alto a sinistra in questo punto. Non riceve mai né clic né
    /// tastiera.
    Note { x: u16, y: u16 },
    /// Come [`Self::Note`], ma `x` indica il centro e `y` la distanza della parte utile dal lato inferiore.
    NoteAbove { x: u16, y: u16 },
    /// Nell'angolo in basso a destra della parte libera per le finestre. Riceve i clic, ma non la tastiera quando
    /// compare: non interrompe chi scrive.
    Corner,
    /// Tutta la parte libera per le finestre, qualunque siano le dimensioni chieste. Riceve la tastiera come
    /// [`Self::Menu`]. Le finestre sotto non si vedono, e può mostrarne le anteprime: vedere [`Previews`].
    Free,
    /// Al centro dello schermo. Solo per la schermata di accesso, vedere [`crate::control::Rights::is_guard`].
    Center,
    /// Come [`Self::Menu`], ma `y` è la distanza della parte utile dal lato inferiore: cresce verso l'alto.
    MenuAbove { x: u16, y: u16 },
    /// Accanto a un punto come [`Self::Note`], ma riceve i clic e può mostrare anteprime. Non riceve la tastiera quando
    /// compare e lascia visibili le finestre sotto.
    Previews { x: u16, y: u16 },
    /// Come [`Self::Previews`], ma nel posto di [`Self::NoteAbove`].
    PreviewsAbove { x: u16, y: u16 },
    /// Ciò che l'utente trascina: il centro della superficie segue il puntatore, o il primo dito, anche fuori dallo
    /// schermo. Come [`Self::Note`] non riceve né clic né tastiera. Finché c'è, dock e barra ricevono
    /// [`crate::EventKind::CarriedMoved`].
    Carried,
}

impl Place {
    /// Si vede soltanto.
    #[must_use]
    pub fn is_note(self) -> bool {
        matches!(
            self,
            Self::Note { .. } | Self::NoteAbove { .. } | Self::Carried
        )
    }

    /// Può mostrare [`Previews`].
    #[must_use]
    pub fn has_previews(self) -> bool {
        matches!(
            self,
            Self::Bottom
                | Self::Left
                | Self::Free
                | Self::Previews { .. }
                | Self::PreviewsAbove { .. }
        )
    }
}

/// Superficie senza barra del titolo né cornice, che può essere trasparente e sta sopra a ogni finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    pub place: Place,
    /// Punti attorno alla parte utile, per l'ombra. Non ricevono clic e possono uscire dallo schermo.
    pub border: u16,
    /// Distanza tra la parte utile e il lato dello schermo.
    pub gap: u16,
    /// Raggio degli angoli della parte utile: solo al suo interno la trasparenza mostra lo sfondo sfocato.
    pub radius: u16,
}

impl Panel {
    pub(crate) const LENGTH: usize = 11;

    pub(crate) fn encode(self) -> [u8; Self::LENGTH] {
        let (kind, x, y) = match self.place {
            Place::Top => (0, 0, 0),
            Place::Bottom => (1, 0, 0),
            Place::Left => (2, 0, 0),
            Place::Menu { x, y } => (3, x, y),
            Place::Note { x, y } => (4, x, y),
            Place::NoteAbove { x, y } => (5, x, y),
            Place::Corner => (6, 0, 0),
            Place::Free => (7, 0, 0),
            Place::Center => (8, 0, 0),
            Place::MenuAbove { x, y } => (9, x, y),
            Place::Previews { x, y } => (10, x, y),
            Place::PreviewsAbove { x, y } => (11, x, y),
            Place::Carried => (12, 0, 0),
        };
        let mut data = [kind; Self::LENGTH];
        let numbers = [x, y, self.border, self.gap, self.radius];
        for (target, number) in data[1..].as_chunks_mut().0.iter_mut().zip(numbers) {
            *target = number.to_le_bytes();
        }
        data
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let &[kind, a, b, c, d, e, f, g, h, i, j] = data else {
            return None;
        };
        let [x, y, border, gap, radius] =
            [[a, b], [c, d], [e, f], [g, h], [i, j]].map(u16::from_le_bytes);
        let place = match (kind, x, y) {
            (0, 0, 0) => Place::Top,
            (1, 0, 0) => Place::Bottom,
            (2, 0, 0) => Place::Left,
            (3, ..) => Place::Menu { x, y },
            (4, ..) => Place::Note { x, y },
            (5, ..) => Place::NoteAbove { x, y },
            (6, 0, 0) => Place::Corner,
            (7, 0, 0) => Place::Free,
            (8, 0, 0) => Place::Center,
            (9, ..) => Place::MenuAbove { x, y },
            (10, ..) => Place::Previews { x, y },
            (11, ..) => Place::PreviewsAbove { x, y },
            (12, 0, 0) => Place::Carried,
            _ => return None,
        };
        Some(Self {
            place,
            border,
            gap,
            radius,
        })
    }
}

/// Punti, da ogni lato del primo schermo, che le finestre lasciano liberi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Margins {
    pub top: u16,
    pub bottom: u16,
    pub left: u16,
}

impl Margins {
    pub(crate) fn encode(self) -> [u8; 6] {
        let mut data = [0; 6];
        let numbers = [self.top, self.bottom, self.left];
        for (target, number) in data.as_chunks_mut().0.iter_mut().zip(numbers) {
            *target = number.to_le_bytes();
        }
        data
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let &[a, b, c, d, e, f] = data else {
            return None;
        };
        let [top, bottom, left] = [[a, b], [c, d], [e, f]].map(u16::from_le_bytes);
        Some(Self { top, bottom, left })
    }
}

/// Parte della scrivania che l'utente chiama con la tastiera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Bar,
    Dock,
    /// Elenco delle applicazioni.
    Launcher,
    Settings,
    Notifications,
    /// Controlli rapidi.
    Controls,
    /// Modifica di dock e applicazioni preferite.
    Edit,
    /// Panoramica delle finestre.
    Overview,
    /// Immagine dello schermo.
    Screenshot,
    /// Ricerca di applicazioni, impostazioni e comandi.
    Search,
    /// Testi copiati, da incollare di nuovo.
    Copies,
}

impl Shortcut {
    pub const ALL: [Self; 11] = [
        Self::Bar,
        Self::Dock,
        Self::Launcher,
        Self::Settings,
        Self::Notifications,
        Self::Controls,
        Self::Edit,
        Self::Overview,
        Self::Screenshot,
        Self::Search,
        Self::Copies,
    ];
}

/// Desktop virtuali aperti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Desktops {
    /// Quello visibile, da zero.
    pub current: u8,
    pub count: u8,
}

impl Desktops {
    pub const MAX: u8 = 8;
}

impl Default for Desktops {
    fn default() -> Self {
        Self {
            current: 0,
            count: 1,
        }
    }
}

/// Finestra di un programma qualsiasi, come la conosce la scrivania. Il numero non si ripete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenWindow {
    pub number: u64,
    /// Numero stabilito da chi ha avviato il programma, vedere [`crate::control::Program`].
    pub application: u32,
    /// L'utente la sta usando.
    pub is_focused: bool,
    /// Occupa tutto lo spazio libero.
    pub is_maximized: bool,
    /// Ridotta a icona: non si vede finché l'utente non la richiama.
    pub is_minimized: bool,
    /// Desktop in cui si trova, da zero.
    pub desktop: u8,
    /// Ingrandimento con cui si mostra.
    pub scale: Scale,
    pub title: Title,
}

/// Anteprime, al massimo.
pub const MAX_PREVIEWS: usize = 24;

/// Riquadro in cui il servizio disegna una finestra rimpicciolita, in punti dall'angolo della superficie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Vedere [`OpenWindow::number`].
    pub number: u64,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    /// Lato dell'angolo in basso a destra che l'anteprima lascia libero: lì si vede la superficie, per esempio con
    /// l'icona dell'applicazione. Zero se la copre tutta.
    pub corner: u16,
}

impl Slot {
    const LENGTH: usize = 18;

    fn encode(self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..8].copy_from_slice(&self.number.to_le_bytes());
        let sides = [self.x, self.y, self.width, self.height, self.corner];
        for (target, side) in data[8..].as_chunks_mut().0.iter_mut().zip(sides) {
            *target = side.to_le_bytes();
        }
        data
    }

    fn decode(data: &[u8; Self::LENGTH]) -> Self {
        let &[a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r] = data;
        let [x, y, width, height, corner] =
            [[i, j], [k, l], [m, n], [o, p], [q, r]].map(u16::from_le_bytes);
        Self {
            number: u64::from_le_bytes([a, b, c, d, e, f, g, h]),
            x,
            y,
            width,
            height,
            corner,
        }
    }
}

/// Anteprime di una superficie. Le disegna il servizio: la scrivania non riceve mai il contenuto delle finestre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Previews {
    /// `None` dopo l'ultima.
    slots: [Option<Slot>; MAX_PREVIEWS],
}

impl Previews {
    pub(crate) const MAX_LENGTH: usize = MAX_PREVIEWS * Slot::LENGTH;

    /// Le prime [`MAX_PREVIEWS`].
    #[must_use]
    pub fn new(slots: impl IntoIterator<Item = Slot>) -> Self {
        let mut previews = Self::default();
        for (target, slot) in previews.slots.iter_mut().zip(slots) {
            *target = Some(slot);
        }
        previews
    }

    pub fn slots(&self) -> impl Iterator<Item = Slot> + '_ {
        self.slots.iter().flatten().copied()
    }

    pub(crate) fn encode(&self, mut put: impl FnMut(&[u8])) {
        for slot in self.slots() {
            put(&slot.encode());
        }
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let (chunks, rest) = data.as_chunks();
        let is_valid = rest.is_empty() && chunks.len() <= MAX_PREVIEWS;
        is_valid.then(|| Self::new(chunks.iter().map(Slot::decode)))
    }
}

/// Notifica di un programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notification {
    /// Come in [`OpenWindow::application`].
    pub application: u32,
    /// Nome del programma, stabilito da chi lo ha avviato: il programma non può sceglierne un altro.
    pub name: Title,
    pub message: Message,
}

/// Un testo copiato dall'utente, come lo conosce la scrivania. Il testo intero resta nel servizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copied {
    /// Da ripetere in [`crate::Request::PasteCopy`]. Non si ripete.
    pub number: u32,
    /// Righe del testo.
    pub lines: u32,
    /// Il suo inizio, su una riga sola.
    pub preview: Title,
}

/// Novità sulle finestre aperte, e notifiche. Arriva in un messaggio a parte, senza altri eventi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "esiste solo per il tempo di un messaggio, e il protocollo non usa memoria dinamica"
)]
pub enum News {
    /// Nuova, o cambiata.
    Open(OpenWindow),
    Closed(u64),
    Notified(Notification),
    Desktops(Desktops),
    /// Ciò che la scrivania ha accettato nel dock, vedere [`crate::Request::TakeCargo`].
    Cargo(Cargo),
    /// Risposta a [`crate::Request::ListCopies`]: un testo per volta dal più recente, poi `None`.
    Copied(Option<Copied>),
}

impl News {
    /// Byte, al massimo.
    pub const MAX_LENGTH: usize = 6 + Title::MAX_LENGTH + Message::MAX_LENGTH;

    /// Restituisce il tipo del messaggio e la lunghezza dei dati, scritti all'inizio di `data`.
    pub fn encode(&self, data: &mut [u8; Self::MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Open(window) => {
                let title = window.title.as_bytes();
                data[..8].copy_from_slice(&window.number.to_le_bytes());
                data[8..12].copy_from_slice(&window.application.to_le_bytes());
                data[12] = u8::from(window.is_focused)
                    | u8::from(window.is_maximized) << 1
                    | u8::from(window.is_minimized) << 2;
                data[13] = window.desktop;
                data[14..16].copy_from_slice(&window.scale.percent().to_le_bytes());
                data[16..16 + title.len()].copy_from_slice(title);
                (2, 16 + title.len())
            }
            Self::Closed(number) => {
                data[..8].copy_from_slice(&number.to_le_bytes());
                (3, 8)
            }
            Self::Notified(Notification {
                application,
                name,
                message,
            }) => {
                let name = name.as_bytes();
                let mut length = 0;
                let mut put = |bytes: &[u8]| {
                    data[length..length + bytes.len()].copy_from_slice(bytes);
                    length += bytes.len();
                };
                put(&application.to_le_bytes());
                put(&(name.len() as u16).to_le_bytes());
                put(name);
                message.encode(&mut put);
                (4, length)
            }
            Self::Desktops(Desktops { current, count }) => {
                data[..2].copy_from_slice(&[*current, *count]);
                (5, 2)
            }
            Self::Cargo(cargo) => {
                let mut length = 0;
                cargo.encode(&mut |bytes: &[u8]| {
                    data[length..length + bytes.len()].copy_from_slice(bytes);
                    length += bytes.len();
                });
                (6, length)
            }
            Self::Copied(None) => (7, 0),
            Self::Copied(Some(copied)) => {
                let preview = copied.preview.as_bytes();
                data[..4].copy_from_slice(&copied.number.to_le_bytes());
                data[4..8].copy_from_slice(&copied.lines.to_le_bytes());
                data[8..8 + preview.len()].copy_from_slice(preview);
                (7, 8 + preview.len())
            }
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        if kind == 4 {
            let (name, message) = split(data.get(4..)?)?;
            return Some(Self::Notified(Notification {
                application: word(data, 0)?,
                name: Title::decode(name)?,
                message: Message::decode(message)?,
            }));
        }
        if kind == 6 {
            return Cargo::decode(data).map(Self::Cargo);
        }
        if kind == 7 {
            if data.is_empty() {
                return Some(Self::Copied(None));
            }
            return Some(Self::Copied(Some(Copied {
                number: word(data, 0)?,
                lines: word(data, 4)?,
                preview: Title::decode(data.get(8..)?)?,
            })));
        }
        if kind == 5 {
            let &[current, count] = data else {
                return None;
            };
            let is_valid = current < count && count <= Desktops::MAX;
            return is_valid.then_some(Self::Desktops(Desktops { current, count }));
        }
        let (number, rest) = data.split_first_chunk()?;
        let number = u64::from_le_bytes(*number);
        match (kind, rest) {
            (2, [_, _, _, _, state @ 0..8, desktop, low, high, title @ ..])
                if *desktop < Desktops::MAX =>
            {
                Some(Self::Open(OpenWindow {
                    number,
                    application: word(rest, 0)?,
                    is_focused: state & 1 != 0,
                    is_maximized: state & 2 != 0,
                    is_minimized: state & 4 != 0,
                    desktop: *desktop,
                    scale: Scale::new(u16::from_le_bytes([*low, *high]))?,
                    title: Title::decode(title)?,
                }))
            }
            (3, []) => Some(Self::Closed(number)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Load;

    #[test]
    fn news_survive_the_round_trip() {
        let longest = str::from_utf8(&[b'z'; Title::MAX_LENGTH]).unwrap();
        for title in ["", "Lettera", longest] {
            for state in 0..8 {
                let news = News::Open(OpenWindow {
                    number: u64::MAX - 1,
                    application: 7,
                    is_focused: state & 1 != 0,
                    is_maximized: state & 2 != 0,
                    is_minimized: state & 4 != 0,
                    desktop: 7,
                    scale: Scale::NORMAL,
                    title: Title::new(title),
                });
                let mut data = [0; News::MAX_LENGTH];
                let (kind, length) = news.encode(&mut data);
                assert_eq!(News::decode(kind, &data[..length]), Some(news));
                assert_eq!(News::decode(kind, &data[..12]), None);
            }
        }
        let mut data = [0; News::MAX_LENGTH];
        let (kind, length) = News::Closed(9).encode(&mut data);
        assert_eq!(News::decode(kind, &data[..length]), Some(News::Closed(9)));
        assert_eq!(News::decode(kind, &data[..length + 1]), None);
        let news = News::Cargo(Cargo::named(Load::Folder, longest).unwrap());
        let (kind, length) = news.encode(&mut data);
        assert_eq!(News::decode(kind, &data[..length]), Some(news));
        data[12] = 8;
        assert_eq!(News::decode(2, &data[..14]), None);
        let copied = Copied {
            number: 7,
            lines: u32::MAX,
            preview: Title::new(longest),
        };
        for news in [News::Copied(None), News::Copied(Some(copied))] {
            let (kind, length) = news.encode(&mut data);
            assert_eq!(News::decode(kind, &data[..length]), Some(news));
            assert_eq!(News::decode(kind, &data[..7]), None);
        }
        for (name, title, text) in [(longest, longest, longest), ("Ricette", "Pronto", "")] {
            let news = News::Notified(Notification {
                application: 3,
                name: Title::new(name),
                message: Message::new(title, text),
            });
            let (kind, length) = news.encode(&mut data);
            assert_eq!(News::decode(kind, &data[..length]), Some(news));
            assert_eq!(News::decode(kind, &data[..5]), None);
        }
    }

    #[test]
    fn wrong_panels_are_refused() {
        let panel = Panel {
            place: Place::Menu { x: 1, y: u16::MAX },
            border: 24,
            gap: 12,
            radius: 20,
        };
        let data = panel.encode();
        assert_eq!(Panel::decode(&data), Some(panel));
        assert_eq!(Panel::decode(&data[1..]), None);
        for place in [
            Place::Previews { x: 1, y: 2 },
            Place::PreviewsAbove { x: 1, y: 2 },
        ] {
            let panel = Panel { place, ..panel };
            assert_eq!(Panel::decode(&panel.encode()), Some(panel));
        }
        for kind in [0, 1, 2, 6, 7, 8] {
            let mut data = data;
            data[0] = kind;
            assert_eq!(Panel::decode(&data), None);
        }
        assert_eq!(Margins::decode(&[0; 5]), None);
    }
}
