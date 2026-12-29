use crate::interaction::{name_of, value_of};

/// Conseguenze di un'operazione, che decidono con quali interazioni si può avviare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Free,
    /// Chi la esegue deve offrire l'annullamento.
    Reversible,
    /// Serve una conferma, qualunque sia l'interazione.
    Sensitive,
    /// Serve una conferma e nessun clic o gesto la può avviare.
    Destructive,
}

/// Operazione assegnabile. L'elenco è chiuso: un profilo non può indicare un programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// Disattiva l'interazione, anche se un ambito più generale la definisce.
    Nothing,
    Select,
    Open,
    Preview,
    ContextMenu,
    SelectMany,
    EditMode,
    Scroll,
    Zoom,
    Rotate,
    Back,
    Forward,
    PreviousDesktop,
    NextDesktop,
    WindowOverview,
    ApplicationWindows,
    ShowDesktop,
    Launcher,
    /// Passa alla barra superiore con la tastiera.
    TopBar,
    /// Passa al dock con la tastiera.
    Dock,
    Search,
    /// Testi copiati, da incollare di nuovo.
    ClipboardHistory,
    Settings,
    Notifications,
    QuickControls,
    /// Immagine di ciò che mostra lo schermo.
    Screenshot,
    MinimizeWindow,
    /// Tutto lo spazio che barra e dock lasciano libero.
    MaximizeWindow,
    /// Tutto lo schermo, nascondendo barra e dock.
    FullScreen,
    /// Metà sinistra dello schermo.
    TileLeft,
    TileRight,
    NextWindow,
    /// Dopo questa operazione le frecce spostano la finestra.
    MoveWindow,
    /// Come [`Self::MoveWindow`], per le dimensioni.
    ResizeWindow,
    CloseWindow,
    MoveToTrash,
    LockScreen,
    LogOut,
    ShutDown,
    EmptyTrash,
    DeletePermanently,
}

const NAMES: [(&str, Operation); 41] = [
    ("nessuna", Operation::Nothing),
    ("seleziona", Operation::Select),
    ("apri", Operation::Open),
    ("anteprima", Operation::Preview),
    ("menu-contestuale", Operation::ContextMenu),
    ("selezione-multipla", Operation::SelectMany),
    ("modalità-modifica", Operation::EditMode),
    ("scorri", Operation::Scroll),
    ("zoom", Operation::Zoom),
    ("ruota", Operation::Rotate),
    ("indietro", Operation::Back),
    ("avanti", Operation::Forward),
    ("desktop-precedente", Operation::PreviousDesktop),
    ("desktop-successivo", Operation::NextDesktop),
    ("panoramica-finestre", Operation::WindowOverview),
    ("finestre-applicazione", Operation::ApplicationWindows),
    ("mostra-desktop", Operation::ShowDesktop),
    ("launcher", Operation::Launcher),
    ("barra", Operation::TopBar),
    ("dock", Operation::Dock),
    ("cerca", Operation::Search),
    ("appunti", Operation::ClipboardHistory),
    ("impostazioni", Operation::Settings),
    ("notifiche", Operation::Notifications),
    ("controlli-rapidi", Operation::QuickControls),
    ("immagine-dello-schermo", Operation::Screenshot),
    ("riduci-finestra", Operation::MinimizeWindow),
    ("ingrandisci-finestra", Operation::MaximizeWindow),
    ("schermo-intero", Operation::FullScreen),
    ("affianca-a-sinistra", Operation::TileLeft),
    ("affianca-a-destra", Operation::TileRight),
    ("finestra-successiva", Operation::NextWindow),
    ("sposta-finestra", Operation::MoveWindow),
    ("ridimensiona-finestra", Operation::ResizeWindow),
    ("chiudi-finestra", Operation::CloseWindow),
    ("sposta-nel-cestino", Operation::MoveToTrash),
    ("blocca-schermo", Operation::LockScreen),
    ("termina-sessione", Operation::LogOut),
    ("arresta", Operation::ShutDown),
    ("svuota-cestino", Operation::EmptyTrash),
    ("elimina-definitivamente", Operation::DeletePermanently),
];

impl Operation {
    pub fn all() -> impl Iterator<Item = Self> {
        NAMES.iter().map(|(_, operation)| *operation)
    }

    /// Nome nei file esportati, stabile fra le versioni.
    pub fn name(self) -> &'static str {
        name_of(&NAMES, self)
    }

    /// Testo per l'utente.
    pub fn label(self) -> &'static str {
        match self {
            Self::Nothing => "Nessuna azione",
            Self::Select => "Seleziona",
            Self::Open => "Apri",
            Self::Preview => "Anteprima",
            Self::ContextMenu => "Menu contestuale",
            Self::SelectMany => "Selezione multipla",
            Self::EditMode => "Modifica disposizione",
            Self::Scroll => "Scorri",
            Self::Zoom => "Zoom",
            Self::Rotate => "Ruota",
            Self::Back => "Indietro",
            Self::Forward => "Avanti",
            Self::PreviousDesktop => "Desktop precedente",
            Self::NextDesktop => "Desktop successivo",
            Self::WindowOverview => "Panoramica delle finestre",
            Self::ApplicationWindows => "Finestre dell'applicazione",
            Self::ShowDesktop => "Mostra il desktop",
            Self::Launcher => "Applicazioni",
            Self::TopBar => "Barra",
            Self::Dock => "Dock",
            Self::Search => "Cerca",
            Self::ClipboardHistory => "Cronologia degli appunti",
            Self::Settings => "Impostazioni",
            Self::Notifications => "Notifiche",
            Self::QuickControls => "Controlli rapidi",
            Self::Screenshot => "Immagine dello schermo",
            Self::MinimizeWindow => "Riduci a icona",
            Self::MaximizeWindow => "Ingrandisci la finestra",
            Self::FullScreen => "Schermo intero",
            Self::TileLeft => "Affianca la finestra a sinistra",
            Self::TileRight => "Affianca la finestra a destra",
            Self::NextWindow => "Passa a un'altra finestra",
            Self::MoveWindow => "Sposta la finestra con la tastiera",
            Self::ResizeWindow => "Ridimensiona la finestra con la tastiera",
            Self::CloseWindow => "Chiudi la finestra",
            Self::MoveToTrash => "Sposta nel Cestino",
            Self::LockScreen => "Blocca lo schermo",
            Self::LogOut => "Termina la sessione",
            Self::ShutDown => "Arresta il computer",
            Self::EmptyTrash => "Svuota il Cestino",
            Self::DeletePermanently => "Elimina definitivamente",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        value_of(&NAMES, name)
    }

    pub fn risk(self) -> Risk {
        match self {
            Self::CloseWindow | Self::MoveToTrash => Risk::Reversible,
            Self::LogOut | Self::ShutDown => Risk::Sensitive,
            Self::EmptyTrash | Self::DeletePermanently => Risk::Destructive,
            _ => Risk::Free,
        }
    }

    /// Segue il movimento delle dita invece di avvenire una volta sola.
    pub fn is_continuous(self) -> bool {
        matches!(self, Self::Scroll | Self::Zoom | Self::Rotate)
    }
}
