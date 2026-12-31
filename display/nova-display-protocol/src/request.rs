use crate::{
    Area, Cargo, Destination, Image, Margins, Message, Panel, Previews, Size, Speech, Title,
    TitleImage, WindowId, word,
};

/// Zone di un [`Damage`], al massimo.
pub const MAX_AREAS: usize = 16;
/// Byte di una richiesta, al massimo.
pub const MAX_REQUEST_LENGTH: usize = 4 + Speech::MAX_LENGTH;

const _: () = assert!(4 + Message::MAX_LENGTH <= MAX_REQUEST_LENGTH);
const _: () = assert!(4 + 2 * Size::LENGTH + Title::MAX_LENGTH <= MAX_REQUEST_LENGTH);
const _: () = assert!(5 + MAX_AREAS * Area::LENGTH <= MAX_REQUEST_LENGTH);
const _: () = assert!(TitleImage::MAX_LENGTH <= MAX_REQUEST_LENGTH);
const _: () = assert!(4 + Previews::MAX_LENGTH <= MAX_REQUEST_LENGTH);
const _: () = assert!(4 + Panel::LENGTH + Size::LENGTH <= MAX_REQUEST_LENGTH);

/// Forma del puntatore sopra una finestra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    /// Sopra un testo.
    Text,
    /// Sopra un collegamento.
    Hand,
    Wait,
    Forbidden,
    ResizeHorizontal,
    ResizeVertical,
    /// Dall'angolo in alto a sinistra a quello in basso a destra.
    ResizeFalling,
    /// Dall'angolo in basso a sinistra a quello in alto a destra.
    ResizeRising,
    Hidden,
}

impl Cursor {
    pub const ALL: [Self; 10] = [
        Self::Arrow,
        Self::Text,
        Self::Hand,
        Self::Wait,
        Self::Forbidden,
        Self::ResizeHorizontal,
        Self::ResizeVertical,
        Self::ResizeFalling,
        Self::ResizeRising,
        Self::Hidden,
    ];
}

/// Zone cambiate rispetto all'ultima immagine presentata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damage {
    /// `None` dopo la prima zona assente.
    areas: [Option<Area>; MAX_AREAS],
}

impl Damage {
    /// Tutta l'immagine, se le zone sono più di [`MAX_AREAS`].
    #[must_use]
    pub fn new(areas: &[Area], image: Size) -> Self {
        let mut damage = Self {
            areas: [None; MAX_AREAS],
        };
        if areas.len() > MAX_AREAS {
            damage.areas[0] = Some(Area::whole(image));
        } else {
            for (target, area) in damage.areas.iter_mut().zip(areas) {
                *target = Some(*area);
            }
        }
        damage
    }

    /// Le zone possono uscire dall'immagine: vedere [`Area::within`].
    pub fn areas(&self) -> impl Iterator<Item = Area> + '_ {
        self.areas.iter().flatten().copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Chiede una finestra. Effetto: [`crate::EventKind::Configured`], oppure
    /// [`crate::EventKind::Refused`].
    Open {
        window: WindowId,
        /// Dimensioni preferite del contenuto, in punti.
        size: Size,
        /// Sotto queste dimensioni la finestra non si rimpicciolisce.
        minimum: Size,
        title: Title,
    },
    /// Chiude la finestra. Possono ancora arrivare eventi già inviati.
    Close(WindowId),
    SetTitle(WindowId, Title),
    /// Chiede altre dimensioni. Il servizio può non accettarle.
    Resize(WindowId, Size),
    /// Consegna la memoria per la configurazione con questo numero. Handle: la memoria condivisa,
    /// leggibile.
    Attach(WindowId, u32),
    /// Mostra un'immagine dell'ultima memoria consegnata. Effetto: [`crate::EventKind::Shown`], quando è
    /// sullo schermo; se un'altra la sostituisce prima, solo [`crate::EventKind::Released`].
    Present(WindowId, Image, Damage),
    SetCursor(WindowId, Cursor),
    /// Risponde a [`crate::EventKind::Ping`].
    Pong,
    /// Mette negli appunti un testo UTF-8, lungo questi byte. Handle: la memoria condivisa che lo
    /// contiene, leggibile. Vale solo se l'utente sta usando una finestra del programma.
    Copy(u32),
    /// Come [`Self::Copy`], per una password: dopo [`crate::BRIEF_COPY`] il testo sparisce dagli appunti.
    CopyBriefly(u32),
    /// Legge gli appunti. Handle: la memoria condivisa in cui scriverli. Effetto:
    /// [`crate::EventKind::Pasted`]. Vale solo se l'utente sta usando una finestra del programma.
    Paste,
    /// Legge ciò che mostra uno schermo, a partire da zero. Handle: la memoria condivisa in cui scriverlo,
    /// una riga dopo l'altra. Effetto: [`crate::EventKind::Captured`], che va atteso prima di chiedere
    /// un'altra immagine.
    Capture(u32),
    /// Chiede una superficie della scrivania, con queste dimensioni, bordo compreso. Come [`Self::Open`]; a ogni
    /// altro programma arriva [`crate::EventKind::Refused`].
    OpenPanel {
        window: WindowId,
        panel: Panel,
        size: Size,
    },
    /// Mostra una notifica all'utente, con il nome che ha stabilito chi ha avviato il programma. Senza il permesso non
    /// ha effetto.
    Notify(Message),
    // Le prossime spettano solo alla scrivania: chiunque altro perde il canale.
    /// Spazio che le finestre lasciano libero. Resta anche se la scrivania si interrompe.
    Reserve(Margins),
    /// Porta davanti la finestra con questo numero, vedere [`crate::OpenWindow`].
    Activate(u64),
    /// Assegna la tastiera a una superficie della scrivania, appena si vede.
    TakeKeyboard(WindowId),
    /// Restituisce la tastiera all'ultima finestra usata.
    ReturnKeyboard,
    /// Invia [`crate::EventKind::CloseRequested`] alla finestra con questo numero: il programma decide se chiuderla.
    AskToClose(u64),
    /// Chiede com'è fatto ogni schermo e quanto tempo costa la trasparenza, adesso e a ogni cambiamento degli
    /// schermi. Effetto: [`crate::EventKind::ScreenDescribed`] per ogni schermo, dal primo, poi
    /// [`crate::EventKind::TransparencyMeasured`].
    DescribeScreens,
    /// Mostra il desktop virtuale con questo indice. Quello dopo l'ultimo è nuovo.
    ShowDesktop(u8),
    /// Sposta la finestra con questo numero in un desktop, e lo mostra.
    MoveToDesktop(u64, u8),
    /// Anteprime da mostrare in una superficie che può averne, vedere [`crate::Place::has_previews`], al posto di quelle di prima.
    ShowPreviews(WindowId, Previews),
    /// Blocca lo schermo, se l'utente può poi sbloccarlo.
    Lock,
    /// Ciò che un lettore dello schermo può dire del componente in uso, di qualsiasi programma. Vale solo per la
    /// finestra che riceve la tastiera: di ogni altra non si legge nulla.
    Describe(WindowId, Speech),
    /// Ciò che l'utente sta trascinando può uscire da questa finestra, o non più. Vale solo mentre la finestra ha il
    /// puntatore o un dito premuto. Effetto: [`crate::EventKind::CargoOut`].
    Carry(WindowId, Option<Cargo>),
    /// Accetta ciò che l'utente ha appena lasciato, dopo [`crate::EventKind::CargoDropped`]. Spetta alla scrivania.
    TakeCargo(Destination),
    /// Passa alla disposizione di tastiera seguente, fino allo sblocco. Spetta solo alla schermata di accesso: chiunque
    /// altro perde il canale. Effetto: [`crate::EventKind::KeyboardSet`].
    NextKeyboard,
    /// Passa dalla disposizione scelta a una con le lettere latine, e viceversa. Spetta alla scrivania. Non fa nulla se
    /// quella scelta ha già le lettere latine. Effetto: [`crate::EventKind::KeyboardSet`].
    SwitchKeyboard,
    /// Chiede i testi che l'utente ha copiato, senza le password. Spetta alla scrivania. Risposta:
    /// [`crate::News::Copied`].
    ListCopies,
    /// Rimette negli appunti uno di quei testi e lo incolla nell'ultima finestra usata, che riprende la tastiera, come se
    /// l'utente premesse Ctrl+V. Spetta alla scrivania. Un testo che non c'è più non si incolla.
    PasteCopy(u32),
    /// Mostra un titolo disegnato dalla scrivania, che ha anche i caratteri installati dall'utente, al posto di quello
    /// che disegnerebbe il servizio. Handle: la memoria condivisa con l'immagine, leggibile, che il servizio copia subito.
    DrawTitle(TitleImage),
    /// Questa finestra riceverebbe, o no, ciò che l'utente le sta trascinando sopra. Risponde a
    /// [`crate::EventKind::CargoOver`], e vale finché non cambia. Senza, non riceve nulla.
    AcceptCargo(WindowId, bool),
    /// Consegna ciò che l'utente ha trascinato via: un testo UTF-8 lungo questi byte. Handle: la memoria condivisa che lo
    /// contiene, leggibile. Risponde a [`crate::EventKind::CargoWanted`]: altrimenti non ha effetto.
    GiveCargo(u32),
    /// Legge ciò che l'utente ha lasciato su una finestra del programma, una volta sola. Handle: la memoria condivisa in
    /// cui scriverlo. Effetto: [`crate::EventKind::Pasted`], con zero se non c'è nulla.
    ReadCargo,
}

impl Request {
    /// Handle che accompagnano la richiesta.
    #[must_use]
    pub fn handles(&self) -> usize {
        usize::from(matches!(
            self,
            Self::Attach(..)
                | Self::Copy(_)
                | Self::CopyBriefly(_)
                | Self::Paste
                | Self::Capture(_)
                | Self::DrawTitle(_)
                | Self::GiveCargo(_)
                | Self::ReadCargo
        ))
    }

    /// Restituisce il tipo del messaggio e la lunghezza dei dati, scritti all'inizio di `data`.
    pub fn encode(&self, data: &mut [u8; MAX_REQUEST_LENGTH]) -> (u32, usize) {
        let mut length = 0;
        let mut put = |bytes: &[u8]| {
            data[length..length + bytes.len()].copy_from_slice(bytes);
            length += bytes.len();
        };
        let kind = match self {
            Self::Open {
                window,
                size,
                minimum,
                title,
            } => {
                put(&window.0.to_le_bytes());
                put(&size.encode());
                put(&minimum.encode());
                put(title.as_bytes());
                1
            }
            Self::Close(window) => {
                put(&window.0.to_le_bytes());
                2
            }
            Self::SetTitle(window, title) => {
                put(&window.0.to_le_bytes());
                put(title.as_bytes());
                3
            }
            Self::Resize(window, size) => {
                put(&window.0.to_le_bytes());
                put(&size.encode());
                4
            }
            Self::Attach(window, configuration) => {
                put(&window.0.to_le_bytes());
                put(&configuration.to_le_bytes());
                5
            }
            Self::Present(window, image, damage) => {
                put(&window.0.to_le_bytes());
                put(&[*image as u8]);
                for area in damage.areas() {
                    put(&area.encode());
                }
                6
            }
            Self::SetCursor(window, cursor) => {
                put(&window.0.to_le_bytes());
                put(&[*cursor as u8]);
                7
            }
            Self::Pong => 8,
            Self::Copy(length) => {
                put(&length.to_le_bytes());
                9
            }
            Self::CopyBriefly(length) => {
                put(&length.to_le_bytes());
                27
            }
            Self::Paste => 10,
            Self::Capture(screen) => {
                put(&screen.to_le_bytes());
                11
            }
            Self::OpenPanel {
                window,
                panel,
                size,
            } => {
                put(&window.0.to_le_bytes());
                put(&panel.encode());
                put(&size.encode());
                12
            }
            Self::Reserve(margins) => {
                put(&margins.encode());
                13
            }
            Self::Activate(number) => {
                put(&number.to_le_bytes());
                14
            }
            Self::TakeKeyboard(window) => {
                put(&window.0.to_le_bytes());
                15
            }
            Self::ReturnKeyboard => 16,
            Self::Lock => 23,
            Self::NextKeyboard => 25,
            Self::SwitchKeyboard => 26,
            Self::ListCopies => 30,
            Self::DrawTitle(image) => {
                image.encode(&mut put);
                35
            }
            Self::PasteCopy(number) => {
                put(&number.to_le_bytes());
                31
            }
            Self::AcceptCargo(window, is_accepted) => {
                put(&window.0.to_le_bytes());
                put(&[u8::from(*is_accepted)]);
                32
            }
            Self::GiveCargo(length) => {
                put(&length.to_le_bytes());
                33
            }
            Self::ReadCargo => 34,
            Self::Describe(window, text) => {
                put(&window.0.to_le_bytes());
                put(text.as_bytes());
                24
            }
            Self::Carry(window, cargo) => {
                put(&window.0.to_le_bytes());
                if let Some(cargo) = cargo {
                    cargo.encode(&mut put);
                }
                28
            }
            Self::TakeCargo(destination) => {
                put(&[*destination as u8]);
                29
            }
            Self::AskToClose(number) => {
                put(&number.to_le_bytes());
                17
            }
            Self::DescribeScreens => 18,
            Self::Notify(message) => {
                message.encode(&mut put);
                19
            }
            Self::ShowDesktop(index) => {
                put(&[*index]);
                20
            }
            Self::MoveToDesktop(number, index) => {
                put(&number.to_le_bytes());
                put(&[*index]);
                21
            }
            Self::ShowPreviews(window, previews) => {
                put(&window.0.to_le_bytes());
                previews.encode(&mut put);
                22
            }
        };
        (kind, length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (8, []) => return Some(Self::Pong),
            (10, []) => return Some(Self::Paste),
            (27, &[a, b, c, d]) => {
                return Some(Self::CopyBriefly(u32::from_le_bytes([a, b, c, d])));
            }
            (9, &[a, b, c, d]) => return Some(Self::Copy(u32::from_le_bytes([a, b, c, d]))),
            (11, &[a, b, c, d]) => return Some(Self::Capture(u32::from_le_bytes([a, b, c, d]))),
            (13, _) => return Margins::decode(data).map(Self::Reserve),
            (14 | 17, _) => {
                let number = u64::from_le_bytes(data.try_into().ok()?);
                return Some(match kind {
                    14 => Self::Activate(number),
                    _ => Self::AskToClose(number),
                });
            }
            (16, []) => return Some(Self::ReturnKeyboard),
            (23, []) => return Some(Self::Lock),
            (25, []) => return Some(Self::NextKeyboard),
            (26, []) => return Some(Self::SwitchKeyboard),
            (30, []) => return Some(Self::ListCopies),
            (35, _) => return TitleImage::decode(data).map(Self::DrawTitle),
            (31, &[a, b, c, d]) => {
                return Some(Self::PasteCopy(u32::from_le_bytes([a, b, c, d])));
            }
            (33, &[a, b, c, d]) => {
                return Some(Self::GiveCargo(u32::from_le_bytes([a, b, c, d])));
            }
            (34, []) => return Some(Self::ReadCargo),
            (18, []) => return Some(Self::DescribeScreens),
            (29, [0]) => return Some(Self::TakeCargo(Destination::Dock)),
            (29, [1]) => return Some(Self::TakeCargo(Destination::Trash)),
            (20, &[index]) => return Some(Self::ShowDesktop(index)),
            (21, _) => {
                let (number, index) = data.split_first_chunk()?;
                let &[index] = index else {
                    return None;
                };
                let number = u64::from_le_bytes(*number);
                return Some(Self::MoveToDesktop(number, index));
            }
            (19, _) => return Message::decode(data).map(Self::Notify),
            _ => {}
        }
        let window = WindowId(word(data, 0)?);
        let rest = &data[4..];
        match (kind, rest) {
            (1, _) => Some(Self::Open {
                window,
                size: Size::decode(rest)?,
                minimum: Size::decode(rest.get(Size::LENGTH..)?)?,
                title: Title::decode(rest.get(2 * Size::LENGTH..)?)?,
            }),
            (2, []) => Some(Self::Close(window)),
            (3, _) => Some(Self::SetTitle(window, Title::decode(rest)?)),
            (4, _) if rest.len() == Size::LENGTH => Some(Self::Resize(window, Size::decode(rest)?)),
            (5, _) if rest.len() == 4 => Some(Self::Attach(window, word(rest, 0)?)),
            (6, [image, areas @ ..]) => Some(Self::Present(
                window,
                Image::decode(*image)?,
                decode_damage(areas)?,
            )),
            (7, &[code]) => {
                let cursor = Cursor::ALL
                    .into_iter()
                    .find(|cursor| *cursor as u8 == code)?;
                Some(Self::SetCursor(window, cursor))
            }
            (12, _) if rest.len() == Panel::LENGTH + Size::LENGTH => {
                let (panel, size) = rest.split_at(Panel::LENGTH);
                Some(Self::OpenPanel {
                    window,
                    panel: Panel::decode(panel)?,
                    size: Size::decode(size)?,
                })
            }
            (15, []) => Some(Self::TakeKeyboard(window)),
            (22, _) => Some(Self::ShowPreviews(window, Previews::decode(rest)?)),
            (32, &[is_accepted @ 0..=1]) => Some(Self::AcceptCargo(window, is_accepted == 1)),
            (28, []) => Some(Self::Carry(window, None)),
            (28, _) => Some(Self::Carry(window, Some(Cargo::decode(rest)?))),
            (24, _) => Some(Self::Describe(window, Speech::decode(rest)?)),
            _ => None,
        }
    }
}

fn decode_damage(data: &[u8]) -> Option<Damage> {
    let (chunks, rest) = data.as_chunks();
    if !rest.is_empty() || chunks.len() > MAX_AREAS {
        return None;
    }
    let mut damage = Damage {
        areas: [None; MAX_AREAS],
    };
    for (target, chunk) in damage.areas.iter_mut().zip(chunks) {
        *target = Some(Area::decode(chunk)?);
    }
    Some(damage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Load, MAX_PREVIEWS, Place, Scale, Slot};

    const WINDOW: WindowId = WindowId(0x0102_0304);

    fn size(width: u32, height: u32) -> Size {
        Size::new(width, height).unwrap()
    }

    fn area(x: u32) -> Area {
        Area {
            x,
            y: 2,
            size: size(3, 4),
        }
    }

    fn requests() -> impl IntoIterator<Item = Request> {
        let longest = str::from_utf8(&[b'z'; Title::MAX_LENGTH]).unwrap();
        let said = str::from_utf8(&[b'z'; Speech::MAX_LENGTH]).unwrap();
        let open = |title| Request::Open {
            window: WINDOW,
            size: size(640, 480),
            minimum: size(200, 100),
            title: Title::new(title),
        };
        let image = size(100, 100);
        [
            open(longest),
            open(""),
            Request::Close(WINDOW),
            Request::SetTitle(WINDOW, Title::new("Perché no")),
            Request::Resize(WINDOW, size(1, 8192)),
            Request::Attach(WINDOW, u32::MAX),
            Request::Present(WINDOW, Image::First, Damage::new(&[], image)),
            Request::Present(
                WINDOW,
                Image::Second,
                Damage::new(
                    &core::array::from_fn::<_, MAX_AREAS, _>(|x| area(x as u32)),
                    image,
                ),
            ),
            Request::Present(WINDOW, Image::Second, Damage::new(&[area(1)], image)),
            Request::SetCursor(WINDOW, Cursor::Hidden),
            Request::Pong,
            Request::NextKeyboard,
            Request::SwitchKeyboard,
            Request::ListCopies,
            Request::DrawTitle(TitleImage {
                number: u64::MAX - 1,
                title: Title::new(longest),
                scale: Scale::new(150).unwrap(),
                width: 512,
                height: 256,
            }),
            Request::PasteCopy(u32::MAX - 6),
            Request::AcceptCargo(WINDOW, true),
            Request::AcceptCargo(WINDOW, false),
            Request::GiveCargo(u32::MAX),
            Request::ReadCargo,
            Request::Carry(WINDOW, Some(Cargo::text())),
            Request::Copy(u32::MAX),
            Request::CopyBriefly(7),
            Request::Paste,
            Request::Capture(1),
            Request::OpenPanel {
                window: WINDOW,
                panel: Panel {
                    place: Place::Menu { x: 3, y: 500 },
                    border: 24,
                    gap: 0,
                    radius: 300,
                },
                size: size(300, 200),
            },
            Request::OpenPanel {
                window: WINDOW,
                panel: Panel {
                    place: Place::NoteAbove { x: 9, y: 80 },
                    border: 2,
                    gap: 0,
                    radius: 0,
                },
                size: size(90, 20),
            },
            Request::Reserve(Margins {
                top: 40,
                bottom: 1,
                left: u16::MAX,
            }),
            Request::Activate(u64::MAX - 5),
            Request::TakeKeyboard(WINDOW),
            Request::ReturnKeyboard,
            Request::Lock,
            Request::AskToClose(3),
            Request::ShowDesktop(7),
            Request::MoveToDesktop(u64::MAX, 2),
            Request::DescribeScreens,
            Request::Notify(Message::new(longest, longest)),
            Request::Notify(Message::new("Fatto", "")),
            Request::Describe(WINDOW, Speech::new("Elimina, pulsante")),
            Request::Describe(WINDOW, Speech::new(said)),
            Request::Carry(WINDOW, None),
            Request::Carry(WINDOW, Some(Cargo::items())),
            Request::Carry(WINDOW, Cargo::named(Load::Folder, longest)),
            Request::TakeCargo(Destination::Dock),
            Request::TakeCargo(Destination::Trash),
            Request::ShowPreviews(WINDOW, Previews::default()),
            Request::ShowPreviews(
                WINDOW,
                Previews::new((0..MAX_PREVIEWS as u64).map(|number| Slot {
                    number,
                    x: 1,
                    y: 2,
                    width: u16::MAX,
                    height: 300,
                    corner: 400,
                })),
            ),
        ]
    }

    #[test]
    fn requests_survive_the_round_trip() {
        for request in requests() {
            let mut data = [0; MAX_REQUEST_LENGTH];
            let (kind, length) = request.encode(&mut data);
            assert_eq!(Request::decode(kind, &data[..length]), Some(request));
        }
    }

    #[test]
    fn truncated_and_random_requests_never_panic() {
        for request in requests() {
            let mut data = [0; MAX_REQUEST_LENGTH];
            let (kind, length) = request.encode(&mut data);
            for end in 0..length {
                // Un testo più corto è valido, una lunghezza fissa no.
                if let Some(decoded) = Request::decode(kind, &data[..end]) {
                    assert!(matches!(
                        decoded,
                        Request::Open { .. }
                            | Request::SetTitle(..)
                            | Request::Present(..)
                            | Request::Notify(..)
                            | Request::ShowPreviews(..)
                            | Request::Describe(..)
                            | Request::Carry(..)
                            | Request::DrawTitle(..)
                    ));
                }
            }
        }
        let mut state = 1_u32;
        let mut data = [0; MAX_REQUEST_LENGTH];
        for round in 0..20_000_usize {
            for byte in &mut data {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                // Molti zeri, così anche i valori piccoli sono frequenti.
                *byte = if state >> 31 == 0 {
                    0
                } else {
                    (state >> 16) as u8
                };
            }
            let _ = Request::decode(round as u32 % 36, &data[..round % data.len()]);
        }
    }

    #[test]
    fn wrong_requests_are_refused() {
        let zero_size = [0; 12];
        for (kind, data) in [
            (0, &[0; 4][..]),
            (28, &[0; 5]),
            (28, &[0; 3]),
            (30, &[0]),
            (31, &[0; 3]),
            (31, &[0; 5]),
            // Senza ingrandimento, vuota, troppo grande.
            (35, &[0; 14]),
            (35, &[0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 0, 0, 9, 0]),
            (35, &[0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 1, 2, 1, 2]),
            (29, &[2]),
            (29, &[]),
            (18, &[0; 4]),
            (19, &[0; 4]),
            (17, &[0; 4]),
            (12, &[0; 23]),
            (13, &[0; 5]),
            (14, &[0; 9]),
            (15, &[0; 3]),
            (16, &[0]),
            (9, &[0; 5]),
            (10, &[0]),
            (11, &[0; 3]),
            (2, &[0; 5]),
            (2, &[0; 3]),
            (4, &zero_size),
            (5, &[0; 9]),
            (6, &[0, 0, 0, 0, 2]),
            (6, &[0; 5 + 15]),
            // Zona vuota.
            (6, &[0; 5 + 16]),
            (7, &[0, 0, 0, 0, 10]),
            (8, &[0]),
        ] {
            assert_eq!(Request::decode(kind, data), None, "{kind} {data:?}");
        }
        assert_eq!(Request::decode(6, &[1; 5 + 17 * 16]), None);
    }

    #[test]
    fn too_many_areas_become_the_whole_image() {
        let image = size(30, 20);
        let damage = Damage::new(&[area(0); MAX_AREAS + 1], image);
        assert!(damage.areas().eq([Area::whole(image)]));
    }
}
