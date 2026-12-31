use core::time::Duration;

use crate::{Image, Load, Point, Scale, Shortcut, Size, WindowId, word};

/// Byte di un evento.
const LENGTH: usize = 24;
/// Eventi di un messaggio, al massimo.
pub const MAX_EVENTS: usize = 1024 / LENGTH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Non ha significato per [`EventKind::Ping`] e per ciò che non riguarda una finestra.
    pub window: WindowId,
    pub kind: EventKind,
}

/// Come deve apparire una finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Configuration {
    /// Da ripetere in [`crate::Request::Attach`].
    pub number: u32,
    /// Dimensioni del contenuto, in punti. La barra del titolo, disegnata dal servizio, è esclusa.
    pub size: Size,
    pub scale: Scale,
}

/// Gli istanti sono misurati dall'orologio monotono del sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Configured(Configuration),
    /// La finestra non è stata aperta.
    Refused(Refusal),
    /// Il programma può di nuovo modificare l'immagine, se appartiene alla memoria attuale: l'evento può
    /// arrivare quando il programma ne ha già consegnata un'altra.
    Released {
        image: Image,
        /// Configurazione della memoria.
        configuration: u32,
    },
    /// L'ultima immagine è sullo schermo: è il momento di disegnare la successiva.
    Shown(Duration),
    /// L'utente vuole chiudere la finestra. Il programma decide, per esempio dopo aver chiesto se
    /// salvare.
    CloseRequested,
    /// Il servizio controlla che il programma risponda. Va restituito [`crate::Request::Pong`].
    Ping,
    /// La finestra riceve la tastiera, oppure non più: in questo caso i tasti premuti vanno considerati
    /// rilasciati, perché il loro rilascio non arriva.
    Focused(bool),
    /// Il puntatore è entrato nella finestra o si è mosso.
    PointerMoved {
        position: Point,
        time: Duration,
    },
    /// Il puntatore è uscito dalla finestra. I pulsanti premuti vanno considerati annullati.
    PointerLeft,
    /// Un pulsante è cambiato nell'ultima posizione comunicata.
    PointerButton {
        button: Button,
        is_pressed: bool,
        time: Duration,
    },
    /// Rotellina o touchpad, in 256esimi di punto. Valori positivi mostrano ciò che sta a destra e in
    /// basso.
    Scrolled {
        amount: Point,
        time: Duration,
    },
    /// Un dito sullo schermo. Tutti i cambiamenti di uno stesso istante precedono
    /// [`Self::TouchFrame`].
    Touch {
        finger: u16,
        phase: Phase,
        position: Point,
    },
    TouchFrame(Duration),
    /// Tasto fisico, con il codice della pagina 7 delle tabelle USB HID. Il testo arriva a parte.
    Key {
        code: u16,
        is_pressed: bool,
        is_repeated: bool,
        modifiers: Modifiers,
        time: Duration,
    },
    /// Carattere prodotto dalla tastiera, secondo la disposizione scelta. Mai un carattere di controllo.
    Text(char),
    /// Gli appunti contengono un testo lungo questi byte, zero se sono vuoti. Se superano la memoria
    /// consegnata non è stato scritto nulla. Non riguarda una finestra.
    Pasted(u32),
    /// Lo schermo ha queste dimensioni, in pixel. Se l'immagine supera la memoria consegnata non è stato
    /// scritto nulla. Non riguarda una finestra.
    Captured(Size),
    /// Una richiesta non è stata eseguita. Non riguarda una finestra.
    Denied(Operation, Denial),
    /// Aspetto scelto dall'utente. Arriva per primo a ogni nuovo canale e poi a ogni cambiamento. Non riguarda
    /// una finestra.
    Styled(Appearance),
    /// L'utente vuole usare con la tastiera una parte della scrivania, che è la sola a ricevere questo evento.
    Called(Shortcut),
    /// Conclude la risposta a [`crate::Request::DescribeScreens`], con una precisione di un microsecondo. Non
    /// riguarda una finestra.
    TransparencyMeasured(TransparencyCost),
    /// Come riconoscere clic e trascinamenti. Arriva a ogni cambiamento, e a ogni nuovo canale se non è il valore
    /// predefinito. Non riguarda una finestra.
    PointingSet(Pointing),
    /// Uno schermo collegato, vedere [`crate::Request::DescribeScreens`]. Non riguarda una finestra.
    ScreenDescribed(ScreenInfo),
    /// Disposizione in uso. Arriva alla schermata di accesso, per prima e a ogni cambiamento: chi scrive una password
    /// senza vederla deve sapere che cosa producono i tasti. Alla scrivania arriva quando ce n'è un'altra con cui si
    /// alterna, o quando smette di esserci. Non riguarda una finestra.
    KeyboardSet {
        layout: KeyboardLayout,
        /// Quella a cui si passa con [`crate::Request::SwitchKeyboard`] o con la scorciatoia.
        other: Option<KeyboardLayout>,
    },
    /// Ciò che la scrivania mostra sotto al puntatore, vedere [`crate::Place::Carried`], è qui rispetto a questa sua
    /// superficie, anche quando ne sta fuori. Arriva a ogni spostamento dell'uno o dell'altra.
    CarriedMoved(Point),
    /// Ciò che si trascina, vedere [`crate::Request::Carry`], è uscito dalla finestra di partenza, o ci è tornato. Arriva a
    /// quella finestra, che finché è fuori non deve lasciarlo su nulla di proprio, e alla scrivania. Il nome non c'è.
    CargoOut(Option<Load>),
    /// L'utente lo ha lasciato fuori. Arriva alla scrivania, che può accettarlo con [`crate::Request::TakeCargo`].
    CargoDropped,
    /// La scrivania lo ha accettato nel Cestino: spetta alla finestra di partenza eliminarlo.
    CargoDiscarded,
    /// La memoria della sessione sta finendo: il programma libera ciò che può preparare di nuovo, vedere
    /// [`crate::control::FREE_MEMORY`]. Non riguarda una finestra.
    MemoryLow,
    /// L'utente trascina qualcosa di un altro programma sopra a questa finestra. Arriva a ogni spostamento. Chi lo può
    /// ricevere in questo punto risponde con [`crate::Request::AcceptCargo`]. Che cosa sia, oltre al genere, non si sa.
    CargoOver {
        load: Load,
        position: Point,
    },
    /// Non è più sopra a questa finestra, oppure l'utente ha rinunciato.
    CargoLeft,
    /// L'utente lo ha lasciato su questa finestra, che lo aveva accettato: si legge con [`crate::Request::ReadCargo`].
    CargoLanded,
    /// L'utente ha lasciato ciò che trascinava su una finestra che lo accetta: spetta a quella di partenza consegnarlo,
    /// con [`crate::Request::GiveCargo`]. Arriva prima del rilascio del pulsante o del dito.
    CargoWanted,
}

/// Disposizione della tastiera, uguale per tutte quelle collegate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyboardLayout {
    #[default]
    Italian,
    American,
    British,
    French,
    Spanish,
    German,
    Polish,
    Greek,
    Russian,
    Ukrainian,
    Hebrew,
    Arabic,
}

impl KeyboardLayout {
    pub const ALL: [Self; 12] = [
        Self::Italian,
        Self::American,
        Self::British,
        Self::French,
        Self::Spanish,
        Self::German,
        Self::Polish,
        Self::Greek,
        Self::Russian,
        Self::Ukrainian,
        Self::Hebrew,
        Self::Arabic,
    ];

    /// Nome per l'utente.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Italian => "Italiana",
            Self::American => "Americana",
            Self::British => "Britannica",
            Self::French => "Francese",
            Self::Spanish => "Spagnola",
            Self::German => "Tedesca",
            Self::Polish => "Polacca",
            Self::Greek => "Greca",
            Self::Russian => "Russa",
            Self::Ukrainian => "Ucraina",
            Self::Hebrew => "Ebraica",
            Self::Arabic => "Araba",
        }
    }

    /// Falso se con i suoi tasti non si scrivono indirizzi, comandi e molte password.
    #[must_use]
    pub fn is_latin(self) -> bool {
        !matches!(
            self,
            Self::Greek | Self::Russian | Self::Ukrainian | Self::Hebrew | Self::Arabic
        )
    }

    /// Quella dopo, in cerchio.
    #[must_use]
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

/// Uno schermo collegato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenInfo {
    /// Posizione tra gli schermi in uso, minore di [`Self::MAX`].
    pub index: u8,
    /// In pixel.
    pub size: Size,
    /// Immagini al secondo, in millesimi. Zero se lo schermo non lo dichiara.
    pub refresh: u32,
    /// Ingrandimento in uso, che può essere minore di quello scelto dall'utente.
    pub scale: Scale,
}

/// Scelte dell'utente su clic, pressioni e trascinamenti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointing {
    /// Tempo massimo tra due clic dello stesso doppio clic, con la precisione di un millisecondo.
    pub double_click: Duration,
    /// Quanto si può muovere il puntatore, o il dito, senza che un clic diventi un trascinamento. Il 100% è il
    /// valore di ogni componente.
    pub movement_percent: u16,
}

impl ScreenInfo {
    /// Schermi che una scheda può avere.
    pub const MAX: u8 = 16;
}

impl Pointing {
    /// Una distanza, adattata a chi non tiene ferma la mano.
    #[must_use]
    pub fn allowed(self, distance: f32) -> f32 {
        distance * f32::from(self.movement_percent) / 100.0
    }
}

impl Default for Pointing {
    fn default() -> Self {
        Self {
            double_click: Duration::from_millis(500),
            movement_percent: 100,
        }
    }
}

/// Richiesta che il servizio può negare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Copy,
    Paste,
    Capture,
}

impl Operation {
    pub const ALL: [Self; 3] = [Self::Copy, Self::Paste, Self::Capture];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    /// L'utente non l'ha permesso.
    Permission,
    /// L'utente non sta usando una finestra del programma.
    Focus,
    /// Lo schermo non esiste.
    Screen,
    /// Lo schermo è bloccato.
    Locked,
}

impl Denial {
    pub const ALL: [Self; 4] = [Self::Permission, Self::Focus, Self::Screen, Self::Locked];
}

/// Nome stabile di un tema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeName([u8; Self::MAX_LENGTH]);

impl ThemeName {
    pub const MAX_LENGTH: usize = 12;

    /// `None` se non è fatto di lettere minuscole, cifre e trattini, o se è troppo lungo.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let mut bytes = [0; Self::MAX_LENGTH];
        bytes
            .get_mut(..name.len())?
            .copy_from_slice(name.as_bytes());
        Self::decode(bytes)
    }

    fn decode(bytes: [u8; Self::MAX_LENGTH]) -> Option<Self> {
        let length = bytes.iter().position(|byte| *byte == 0);
        let (name, rest) = bytes.split_at(length.unwrap_or(Self::MAX_LENGTH));
        let is_valid = !name.is_empty()
            && name
                .iter()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
            && rest.iter().all(|byte| *byte == 0);
        is_valid.then_some(Self(bytes))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.0)
            .unwrap_or_default()
            .trim_end_matches('\0')
    }
}

/// Quanto movimento mostrare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Full,
    Reduced,
    Off,
}

/// Con che aspetto disegnare il contenuto delle finestre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub theme: ThemeName,
    /// Per chi non conosce il tema.
    pub is_dark: bool,
    /// Rosso, verde e blu. `None` segue il tema.
    pub accent: Option<[u8; 3]>,
    pub increased_contrast: bool,
    pub motion: Motion,
    /// Ingrandimento del testo, da 100 a 200.
    pub text_percent: u16,
    /// Il dock sta di lato invece che in basso. Riguarda solo la scrivania.
    pub has_side_dock: bool,
    /// Dimensione del dock, da 80 a 140. Anche questa riguarda solo la scrivania.
    pub dock_percent: u16,
    /// Lo sfondo del contenuto lascia vedere ciò che ha dietro, che il servizio aggiunge già sfocato.
    pub is_transparent: bool,
    /// Un lettore dello schermo attende [`crate::Request::Describe`].
    pub is_read_aloud: bool,
    /// Quarti d'ora da aggiungere a UTC per avere l'ora dell'utente, da [`Self::FIRST_ZONE`] a [`Self::LAST_ZONE`].
    pub utc_quarters: i8,
}

impl Appearance {
    /// Dodici ore prima di UTC.
    pub const FIRST_ZONE: i8 = -48;
    /// Quattordici ore dopo.
    pub const LAST_ZONE: i8 = 56;

    fn record(&self) -> Record {
        let ThemeName([a, b, c, d, long @ ..]) = self.theme;
        let [red, green, blue] = self.accent.unwrap_or_default();
        let zone = self.utc_quarters.clamp(Self::FIRST_ZONE, Self::LAST_ZONE) - Self::FIRST_ZONE;
        let last = u8::from(self.accent.is_some()) | (zone as u8) << 1;
        Record {
            kind: 19,
            flag: u8::from(self.is_dark)
                | u8::from(self.increased_contrast) << 1
                | (self.motion as u8) << 2
                | u8::from(self.has_side_dock) << 4
                | u8::from(self.is_transparent) << 5
                | u8::from(self.is_read_aloud) << 6,
            small: self.text_percent & 0xff | self.dock_percent << 8,
            first: u32::from_le_bytes([red, green, blue, last]),
            second: u32::from_le_bytes([a, b, c, d]),
            long: u64::from_le_bytes(long),
        }
    }

    fn from_record(record: &Record) -> Option<Self> {
        let mut theme = [0; ThemeName::MAX_LENGTH];
        theme[..4].copy_from_slice(&record.second.to_le_bytes());
        theme[4..].copy_from_slice(&record.long.to_le_bytes());
        let [text_percent, dock_percent] = record.small.to_le_bytes().map(u16::from);
        let [r, g, b, last] = record.first.to_le_bytes();
        let zone = (last >> 1) as i8 + Self::FIRST_ZONE;
        Some(Self {
            theme: ThemeName::decode(theme)?,
            is_dark: record.flag & 1 != 0,
            accent: (last & 1 != 0).then_some([r, g, b]),
            increased_contrast: record.flag & 2 != 0,
            motion: match record.flag >> 2 & 3 {
                0 => Motion::Full,
                1 => Motion::Reduced,
                2 => Motion::Off,
                _ => return None,
            },
            text_percent: (100..=200)
                .contains(&text_percent)
                .then_some(text_percent)?,
            has_side_dock: record.flag & 16 != 0,
            dock_percent: (80..=140).contains(&dock_percent).then_some(dock_percent)?,
            is_transparent: record.flag & 32 != 0,
            is_read_aloud: record.flag & 64 != 0,
            utc_quarters: (zone <= Self::LAST_ZONE).then_some(zone)?,
        })
    }
}

/// Tempo per comporre tutti gli schermi, coperti da una finestra, misurato sul computer in uso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransparencyCost {
    pub without: Duration,
    pub with: Duration,
    /// Tempo oltre il quale la scelta automatica rinuncia alla trasparenza.
    pub limit: Duration,
}

impl TransparencyCost {
    /// La trasparenza lascia abbastanza tempo ai programmi.
    #[must_use]
    pub fn is_affordable(&self) -> bool {
        self.with <= self.limit
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Troppe finestre.
    Full = 1,
    /// È una superficie della scrivania, e il programma non lo è.
    Forbidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
    Back,
    Forward,
}

impl Button {
    pub const ALL: [Self; 5] = [
        Self::Primary,
        Self::Secondary,
        Self::Middle,
        Self::Back,
        Self::Forward,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Moved,
    Up,
    /// Il gesto è diventato del sistema: ciò che il programma aveva iniziato va annullato.
    Cancelled,
}

impl Phase {
    pub const ALL: [Self; 4] = [Self::Down, Self::Moved, Self::Up, Self::Cancelled];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// Il tasto con il logo.
    pub system: bool,
}

impl Modifiers {
    fn encode(self) -> u8 {
        u8::from(self.shift)
            | u8::from(self.control) << 1
            | u8::from(self.alt) << 2
            | u8::from(self.system) << 3
    }

    fn decode(flags: u8) -> Option<Self> {
        (flags < 16).then_some(Self {
            shift: flags & 1 != 0,
            control: flags & 2 != 0,
            alt: flags & 4 != 0,
            system: flags & 8 != 0,
        })
    }
}

/// Campi di un evento come si trovano nel messaggio. Quelli che un evento non usa valgono zero.
#[derive(Default, PartialEq)]
struct Record {
    kind: u8,
    flag: u8,
    small: u16,
    first: u32,
    second: u32,
    long: u64,
}

impl Record {
    fn encode(&self, window: WindowId) -> [u8; LENGTH] {
        let mut data = [0; LENGTH];
        data[0] = self.kind;
        data[1] = self.flag;
        data[2..4].copy_from_slice(&self.small.to_le_bytes());
        data[4..8].copy_from_slice(&window.0.to_le_bytes());
        data[8..12].copy_from_slice(&self.first.to_le_bytes());
        data[12..16].copy_from_slice(&self.second.to_le_bytes());
        data[16..].copy_from_slice(&self.long.to_le_bytes());
        data
    }

    fn decode(data: &[u8; LENGTH]) -> Option<(WindowId, Self)> {
        let record = Self {
            kind: data[0],
            flag: data[1],
            small: u16::from_le_bytes([data[2], data[3]]),
            first: word(data, 8)?,
            second: word(data, 12)?,
            long: u64::from(word(data, 16)?) | u64::from(word(data, 20)?) << 32,
        };
        Some((WindowId(word(data, 4)?), record))
    }

    fn point(&self) -> Point {
        Point {
            x: self.first.cast_signed(),
            y: self.second.cast_signed(),
        }
    }

    fn time(&self) -> Duration {
        Duration::from_nanos(self.long)
    }
}

/// Bastano per 584 anni.
fn nanoseconds(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

/// Bastano per un'ora.
fn microseconds(time: Duration) -> u32 {
    u32::try_from(time.as_micros()).unwrap_or(u32::MAX)
}

fn flag(value: u8) -> Option<bool> {
    (value < 2).then_some(value == 1)
}

impl EventKind {
    fn record(self) -> Record {
        let at = |kind: u8, point: Point, time: Duration| Record {
            kind,
            first: point.x.cast_unsigned(),
            second: point.y.cast_unsigned(),
            long: nanoseconds(time),
            ..Record::default()
        };
        let plain = |kind: u8, flag: u8| Record {
            kind,
            flag,
            ..Record::default()
        };
        match self {
            Self::Configured(configuration) => Record {
                kind: 1,
                small: configuration.scale.percent(),
                first: configuration.size.width(),
                second: configuration.size.height(),
                long: configuration.number.into(),
                ..Record::default()
            },
            Self::Refused(refusal) => plain(2, refusal as u8),
            Self::Released {
                image,
                configuration,
            } => Record {
                first: configuration,
                ..plain(3, image as u8)
            },
            Self::Shown(time) => at(4, Point::default(), time),
            Self::CloseRequested => plain(5, 0),
            Self::Ping => plain(6, 0),
            Self::Focused(is_focused) => plain(7, is_focused.into()),
            Self::PointerMoved { position, time } => at(8, position, time),
            Self::PointerLeft => plain(9, 0),
            Self::PointerButton {
                button,
                is_pressed,
                time,
            } => Record {
                flag: is_pressed.into(),
                small: button as u16,
                ..at(10, Point::default(), time)
            },
            Self::Scrolled { amount, time } => at(11, amount, time),
            Self::Touch {
                finger,
                phase,
                position,
            } => Record {
                flag: phase as u8,
                small: finger,
                ..at(12, position, Duration::ZERO)
            },
            Self::TouchFrame(time) => at(13, Point::default(), time),
            Self::Key {
                code,
                is_pressed,
                is_repeated,
                modifiers,
                time,
            } => Record {
                flag: u8::from(is_pressed) | u8::from(is_repeated) << 1,
                small: code,
                first: modifiers.encode().into(),
                ..at(14, Point::default(), time)
            },
            Self::Text(character) => Record {
                kind: 15,
                first: character.into(),
                ..Record::default()
            },
            Self::Pasted(length) => Record {
                kind: 16,
                first: length,
                ..Record::default()
            },
            Self::Captured(size) => Record {
                kind: 17,
                first: size.width(),
                second: size.height(),
                ..Record::default()
            },
            Self::Denied(operation, denial) => Record {
                small: denial as u16,
                ..plain(18, operation as u8)
            },
            Self::Styled(appearance) => appearance.record(),
            Self::Called(shortcut) => plain(20, shortcut as u8),
            Self::TransparencyMeasured(cost) => Record {
                first: microseconds(cost.without),
                second: microseconds(cost.with),
                long: microseconds(cost.limit).into(),
                ..plain(21, 0)
            },
            Self::PointingSet(pointing) => Record {
                first: u32::try_from(pointing.double_click.as_millis()).unwrap_or(u32::MAX),
                small: pointing.movement_percent,
                ..plain(22, 0)
            },
            Self::ScreenDescribed(screen) => Record {
                small: screen.scale.percent(),
                first: screen.size.width(),
                second: screen.size.height(),
                long: screen.refresh.into(),
                ..plain(23, screen.index)
            },
            Self::KeyboardSet { layout, other } => {
                let other = other.map_or(0, |other| other as u8 + 1);
                plain(24, layout as u8 | other << 4)
            }
            Self::CarriedMoved(position) => at(25, position, Duration::ZERO),
            Self::CargoOut(load) => plain(26, load.map_or(0, |load| load as u8)),
            Self::CargoDropped => plain(27, 0),
            Self::CargoDiscarded => plain(28, 0),
            Self::MemoryLow => plain(29, 0),
            Self::CargoOver { load, position } => Record {
                flag: load as u8,
                ..at(30, position, Duration::ZERO)
            },
            Self::CargoLeft => plain(31, 0),
            Self::CargoLanded => plain(32, 0),
            Self::CargoWanted => plain(33, 0),
        }
    }

    fn from_record(record: &Record) -> Option<Self> {
        let kind = match record.kind {
            1 => Self::Configured(Configuration {
                number: record.long.try_into().ok()?,
                size: Size::new(record.first, record.second)?,
                scale: Scale::new(record.small)?,
            }),
            2 if record.flag == Refusal::Full as u8 => Self::Refused(Refusal::Full),
            2 if record.flag == Refusal::Forbidden as u8 => Self::Refused(Refusal::Forbidden),
            3 => Self::Released {
                image: Image::decode(record.flag)?,
                configuration: record.first,
            },
            4 => Self::Shown(record.time()),
            5 => Self::CloseRequested,
            6 => Self::Ping,
            7 => Self::Focused(flag(record.flag)?),
            8 => Self::PointerMoved {
                position: record.point(),
                time: record.time(),
            },
            9 => Self::PointerLeft,
            10 => Self::PointerButton {
                button: *Button::ALL.get(usize::from(record.small))?,
                is_pressed: flag(record.flag)?,
                time: record.time(),
            },
            11 => Self::Scrolled {
                amount: record.point(),
                time: record.time(),
            },
            12 => Self::Touch {
                finger: record.small,
                phase: *Phase::ALL.get(usize::from(record.flag))?,
                position: record.point(),
            },
            13 => Self::TouchFrame(record.time()),
            14 => Self::Key {
                code: record.small,
                is_pressed: record.flag & 1 != 0,
                is_repeated: record.flag & 2 != 0,
                modifiers: Modifiers::decode(record.first.try_into().ok()?)?,
                time: record.time(),
            },
            15 => {
                let character = char::from_u32(record.first)?;
                (!character.is_control()).then_some(Self::Text(character))?
            }
            16 => Self::Pasted(record.first),
            17 => Self::Captured(Size::new(record.first, record.second)?),
            18 => Self::Denied(
                *Operation::ALL.get(usize::from(record.flag))?,
                *Denial::ALL.get(usize::from(record.small))?,
            ),
            19 => Self::Styled(Appearance::from_record(record)?),
            20 => Self::Called(*Shortcut::ALL.get(usize::from(record.flag))?),
            21 => Self::TransparencyMeasured(TransparencyCost {
                without: Duration::from_micros(record.first.into()),
                with: Duration::from_micros(record.second.into()),
                limit: Duration::from_micros(record.long),
            }),
            22 => Self::PointingSet(Pointing {
                double_click: Duration::from_millis(record.first.into()),
                movement_percent: record.small,
            }),
            23 => Self::ScreenDescribed(ScreenInfo {
                index: (record.flag < ScreenInfo::MAX).then_some(record.flag)?,
                size: Size::new(record.first, record.second)?,
                refresh: record.long.try_into().ok()?,
                scale: Scale::new(record.small)?,
            }),
            24 => {
                let at = |index: u8| KeyboardLayout::ALL.get(usize::from(index)).copied();
                Self::KeyboardSet {
                    layout: at(record.flag & 0xf)?,
                    other: match record.flag >> 4 {
                        0 => None,
                        other => Some(at(other - 1)?),
                    },
                }
            }
            25 => Self::CarriedMoved(record.point()),
            26 if record.flag == 0 => Self::CargoOut(None),
            26 => Self::CargoOut(Some(Load::decode(record.flag)?)),
            27 => Self::CargoDropped,
            28 => Self::CargoDiscarded,
            29 => Self::MemoryLow,
            30 => Self::CargoOver {
                load: Load::decode(record.flag)?,
                position: record.point(),
            },
            31 => Self::CargoLeft,
            32 => Self::CargoLanded,
            33 => Self::CargoWanted,
            _ => return None,
        };
        // Un campo che questo evento non usa appartiene a una versione diversa.
        (kind.record() == *record).then_some(kind)
    }
}

/// Scrive i primi eventi all'inizio di `data`. Restituisce quanti ne ha scritti, al massimo
/// [`MAX_EVENTS`], e i byte occupati.
pub fn encode_events(events: &[Event], data: &mut [u8; MAX_EVENTS * LENGTH]) -> (usize, usize) {
    let (records, _) = data.as_chunks_mut();
    let count = events.len().min(MAX_EVENTS);
    for (record, event) in records.iter_mut().zip(events) {
        *record = event.kind.record().encode(event.window);
    }
    (count, count * LENGTH)
}

/// Gli eventi di un messaggio, nell'ordine in cui sono avvenuti. `None` al posto di un evento errato.
/// Il messaggio è errato anche se la lunghezza non è quella di eventi interi: il risultato è `None`.
pub fn decode_events(data: &[u8]) -> Option<impl Iterator<Item = Option<Event>> + '_> {
    let (records, rest) = data.as_chunks();
    if !rest.is_empty() || records.is_empty() {
        return None;
    }
    Some(records.iter().map(|record| {
        let (window, record) = Record::decode(record)?;
        let kind = EventKind::from_record(&record)?;
        Some(Event { window, kind })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Duration = Duration::from_nanos(0x0102_0304_0506_0708);
    const FAR: Point = Point {
        x: i32::MIN,
        y: i32::MAX,
    };

    fn events() -> [Event; 41] {
        let key = |is_pressed, is_repeated| EventKind::Key {
            code: 0x04,
            is_pressed,
            is_repeated,
            modifiers: Modifiers {
                control: true,
                system: true,
                ..Modifiers::default()
            },
            time: TIME,
        };
        let kinds = [
            EventKind::Configured(Configuration {
                number: u32::MAX,
                size: Size::new(800, 600).unwrap(),
                scale: Scale::new(125).unwrap(),
            }),
            EventKind::Refused(Refusal::Full),
            EventKind::Refused(Refusal::Forbidden),
            EventKind::Released {
                image: Image::Second,
                configuration: 7,
            },
            EventKind::Shown(TIME),
            EventKind::CloseRequested,
            EventKind::Ping,
            EventKind::Focused(true),
            EventKind::Focused(false),
            EventKind::PointerMoved {
                position: FAR,
                time: TIME,
            },
            EventKind::PointerLeft,
            EventKind::PointerButton {
                button: Button::Forward,
                is_pressed: true,
                time: TIME,
            },
            EventKind::Scrolled {
                amount: Point { x: 0, y: -256 },
                time: TIME,
            },
            EventKind::Touch {
                finger: 9,
                phase: Phase::Cancelled,
                position: FAR,
            },
            EventKind::TouchFrame(TIME),
            key(true, true),
            key(true, false),
            key(false, false),
            EventKind::Text('è'),
            EventKind::Text('🦀'),
            EventKind::Pasted(u32::MAX),
            EventKind::Captured(Size::new(3840, 2160).unwrap()),
            EventKind::ScreenDescribed(ScreenInfo {
                index: 1,
                size: Size::new(3840, 2160).unwrap(),
                refresh: 143_998,
                scale: Scale::new(150).unwrap(),
            }),
            EventKind::Denied(Operation::Capture, Denial::Screen),
            EventKind::CarriedMoved(FAR),
            EventKind::CargoOut(None),
            EventKind::CargoOut(Some(Load::Items)),
            EventKind::CargoDropped,
            EventKind::CargoDiscarded,
            EventKind::CargoOver {
                load: Load::Text,
                position: FAR,
            },
            EventKind::CargoLeft,
            EventKind::CargoLanded,
            EventKind::CargoWanted,
            EventKind::TransparencyMeasured(TransparencyCost {
                without: Duration::from_micros(2_345),
                with: Duration::from_micros(4_000_000_000),
                limit: Duration::from_micros(3_472),
            }),
            EventKind::Styled(Appearance {
                theme: ThemeName::new("abcdefghi-12").unwrap(),
                is_dark: true,
                accent: Some([0, 0, 0]),
                increased_contrast: true,
                motion: Motion::Off,
                text_percent: 200,
                has_side_dock: true,
                dock_percent: 140,
                is_transparent: !true,
                is_read_aloud: !false,
                utc_quarters: Appearance::LAST_ZONE,
            }),
            EventKind::Styled(Appearance {
                theme: ThemeName::new("a").unwrap(),
                is_dark: false,
                accent: None,
                increased_contrast: false,
                motion: Motion::Reduced,
                text_percent: 100,
                has_side_dock: false,
                dock_percent: 80,
                is_transparent: !false,
                is_read_aloud: !true,
                utc_quarters: Appearance::FIRST_ZONE,
            }),
            EventKind::Called(Shortcut::Dock),
            EventKind::MemoryLow,
            EventKind::PointingSet(Pointing {
                double_click: Duration::from_millis(1500),
                movement_percent: 300,
            }),
            EventKind::KeyboardSet {
                layout: KeyboardLayout::American,
                other: None,
            },
            EventKind::KeyboardSet {
                layout: KeyboardLayout::Italian,
                other: Some(KeyboardLayout::Ukrainian),
            },
        ];
        let mut number = 0;
        kinds.map(|kind| {
            number += 1;
            Event {
                window: WindowId(number),
                kind,
            }
        })
    }

    #[test]
    fn events_survive_the_round_trip_in_order() {
        let mut data = [0; MAX_EVENTS * LENGTH];
        let events = events();
        let (count, length) = encode_events(&events, &mut data);
        assert_eq!(count, events.len());
        let decoded = decode_events(&data[..length]).unwrap();
        assert!(decoded.eq(events.map(Some)));
    }

    #[test]
    fn a_message_holds_a_limited_number_of_events() {
        let mut data = [0; MAX_EVENTS * LENGTH];
        let many = [events()[0]; MAX_EVENTS + 5];
        assert_eq!(encode_events(&many, &mut data), (MAX_EVENTS, data.len()));
        assert!(data.len() <= 1024);
        assert!(decode_events(&[]).is_none());
        assert!(decode_events(&data[..LENGTH + 1]).is_none());
    }

    #[test]
    fn wrong_events_are_recognised_one_by_one() {
        let mut data = [0; MAX_EVENTS * LENGTH];
        let events = events();
        for (index, event) in events.into_iter().enumerate() {
            encode_events(&[event], &mut data);
            // Nessun evento usa tutti i campi con ogni valore: tipo sconosciuto e indicatore errato.
            for (offset, value) in [(0, 0), (0, 34), (1, 77)] {
                let mut wrong = data;
                wrong[offset] = value;
                let decoded = decode_events(&wrong[..LENGTH]).unwrap().next();
                assert_eq!(decoded, Some(None), "evento {index}, byte {offset}");
            }
        }
        // Caratteri inesistenti o di controllo.
        for code in [0xd800_u32, 0x11_0000, 0x0a] {
            encode_events(&events[18..19], &mut data);
            data[8..12].copy_from_slice(&code.to_le_bytes());
            assert_eq!(decode_events(&data[..LENGTH]).unwrap().next(), Some(None));
        }
    }

    #[test]
    fn theme_names_are_simple() {
        for name in ["", "Pure", "blu scuro", "tredici-byte-", "a\0b"] {
            assert_eq!(ThemeName::new(name), None, "{name:?}");
        }
        for name in ["pure", "deep-blue", "dodici-byte-"] {
            assert_eq!(ThemeName::new(name).unwrap().as_str(), name);
        }
    }
}
