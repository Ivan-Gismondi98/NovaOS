//! Messaggi tra NOVA Browser e il motore che disegna le pagine.
//!
//! Il motore è un programma per Linux in un processo isolato: riceve i messaggi dal proprio ingresso e risponde sulla
//! propria uscita. Contiene codice di terzi che legge pagine scritte da chiunque, quindi il browser tratta ciò che
//! arriva da lui come non affidabile: ogni campo ha un limite, e un messaggio che non lo rispetta chiude il motore.
//!
//! Le immagini passano da una memoria condivisa, una alla volta. Il motore la scrive e manda [`Event::Image`]; poi non la
//! tocca finché non riceve [`Command::Taken`].

#![forbid(unsafe_code)]

mod wire;

pub use wire::{Fault, Message, receive, send};

/// Memoria condivisa in cui il motore scrive le immagini, come la vede lui. Vedere `SHARED_PATH` in
/// `compat/nova-linux-abi`.
pub const MEMORY: &str = "/dev/nova/memoria";
/// Lati dell'immagine di una pagina, in pixel.
pub const MAX_SIDE: u16 = 4096;
/// Byte per pixel: rosso, verde, blu e uno senza significato.
pub const PIXEL: usize = 4;
/// Byte di un indirizzo. Comprende anche quelli che contengono la pagina stessa.
pub const MAX_ADDRESS: usize = 64 << 10;
/// Byte di un titolo o di un altro testo breve.
pub const MAX_TEXT: usize = 1 << 10;
/// Byte di una parte di una risorsa.
pub const MAX_PART: usize = 64 << 10;
/// Intestazioni di una richiesta o di una risposta.
pub const MAX_HEADERS: usize = 64;
/// Byte di un'intestazione, con il suo nome.
pub const MAX_HEADER: usize = 16 << 10;
/// Byte di un testo copiato o incollato.
pub const MAX_CLIPBOARD: usize = 192 << 10;
/// Byte di un testo da cercare nella pagina.
pub const MAX_FOUND: usize = 256;
/// Voci di un menu a scelta. Il motore tralascia quelle oltre.
pub const MAX_CHOICES: usize = 1024;
/// Byte di una voce.
pub const MAX_CHOICE: usize = 128;
/// Pixel per ogni punto della pagina, in percentuale.
pub const SCALES: std::ops::RangeInclusive<u16> = 25..=500;
/// Ingrandimenti di una pagina, in percentuale.
pub const ZOOMS: std::ops::RangeInclusive<u16> = 50..=300;
/// Byte del nome di un server.
pub const MAX_HOST: usize = 255;
/// Byte di una connessione che possono attendere chi li riceve, in ogni direzione. Chi ne manda di più sbaglia.
pub const WINDOW: u32 = 256 << 10;
/// Schede aperte insieme.
pub const MAX_TABS: usize = 32;
/// La prima scheda, che c'è sempre finché non la si chiude: chi ne usa una sola non deve indicarla.
pub const FIRST_TAB: u32 = 1;
/// Da qui in poi i numeri delle schede li sceglie il motore, per quelle aperte da una pagina.
pub const OWN_TABS: u32 = 1 << 31;
/// Siti in un elenco. Il motore tralascia quelli oltre.
pub const MAX_SITES: usize = 512;
/// Un bit per ogni genere di richiesta che si può fermare.
pub const MAX_KINDS: u8 = 0b1111;
/// Byte dei cookie con una scadenza, e altrettanti degli altri. Il motore tralascia quelli non usati da più tempo.
pub const MAX_COOKIES: usize = 120 << 10;
/// Byte dei programmi con cui il motore disegna, tutti insieme.
pub const MAX_PROGRAMS: usize = 8 << 20;
/// Istanti di suono al secondo.
pub const SOUND_RATE: u32 = 48_000;
/// Byte di un istante di suono: sinistra e destra, 16 bit con segno, dal meno significativo.
pub const SOUND_FRAME: usize = 4;
/// Byte del contenuto di un messaggio.
pub const MAX_LENGTH: usize = 256 << 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub width: u16,
    pub height: u16,
}

impl Size {
    /// `None` se un lato è zero o troppo lungo.
    #[must_use]
    pub fn new(width: u16, height: u16) -> Option<Self> {
        let is_valid = |side| (1..=MAX_SIDE).contains(&side);
        (is_valid(width) && is_valid(height)).then_some(Self { width, height })
    }

    /// Byte dell'immagine.
    #[must_use]
    pub fn length(self) -> usize {
        usize::from(self.width) * usize::from(self.height) * PIXEL
    }
}

/// Punto della pagina visibile, in pixel dall'angolo in alto a sinistra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

/// Parte della pagina visibile, in pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub start: Point,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Tasti tenuti premuti.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// Forma del puntatore che la pagina chiede.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Text,
    /// Sopra a ciò che si può premere.
    Hand,
    Wait,
    Forbidden,
    ResizeHorizontal,
    ResizeVertical,
    /// Dall'angolo in alto a sinistra a quello in basso a destra.
    ResizeFalling,
    ResizeRising,
    Hidden,
}

/// Ciò che la pagina vuole sapere da chi la guarda. I testi sono suoi: vanno mostrati in modo che non sembrino del
/// browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// Un avviso da chiudere.
    Alert(String),
    /// Sì o no.
    Confirm(String),
    /// Un testo, con quello iniziale.
    Text { message: String, value: String },
    /// Un menu a scelta.
    Choice {
        /// Dove si trova nella pagina.
        area: Area,
        /// Se ne possono scegliere più di una.
        is_multiple: bool,
        choices: Vec<Choice>,
    },
    /// La pagina vuole mostrare notifiche. Sì o no.
    Notifications,
}

/// Voce di un menu a scelta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    /// È il titolo delle voci che seguono, e non si può scegliere.
    pub is_title: bool,
    pub is_disabled: bool,
    pub is_selected: bool,
}

/// Risposta a una [`Question`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Dismiss,
    /// Sì, oppure ho letto.
    Confirm,
    Text(String),
    /// Posti delle voci scelte, da zero.
    Choices(Vec<u16>),
}

/// Che cosa eliminare tra ciò che i siti hanno lasciato.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traces {
    /// Con loro finiscono gli accessi.
    pub cookies: bool,
    /// Ciò che le pagine conservano per sé.
    pub data: bool,
    /// Pagine e immagini tenute pronte per non scaricarle di nuovo. Riguardano sempre tutti i siti.
    pub copies: bool,
}

/// Un sito che ha lasciato qualcosa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub name: String,
    pub has_cookies: bool,
    pub has_data: bool,
}

/// Nome e valore.
pub type Header = (String, Vec<u8>);

/// Quale risultato di una ricerca nella pagina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Il primo da dove si trova la selezione, compresa.
    Here,
    Next,
    Previous,
}

/// Dal browser al motore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// I comandi che seguono riguardano questa scheda, che nasce con la prima pagina.
    Tab(u32),
    /// Questa scheda è quella che si vede: solo lei manda immagini.
    Show(u32),
    /// Chiude questa scheda.
    Close(u32),
    Open(String),
    /// Torna alla pagina precedente, o va alla successiva.
    Back,
    Forward,
    /// Carica di nuovo la pagina mostrata.
    Reload,
    /// Pixel per ogni punto, in percentuale tra [`SCALES`].
    Scale(u16),
    /// Ingrandisce ciò che la pagina contiene, in percentuale tra [`ZOOMS`]. Vale anche per le prossime della stessa scheda.
    Zoom(u16),
    /// Cerca un testo di al massimo [`MAX_FOUND`] byte nella pagina, e seleziona un risultato. Senza testo toglie la selezione.
    Find(String, Step),
    /// Dimensione della pagina visibile. Non deve superare quella della memoria condivisa.
    Resize(Size),
    Move(Point),
    /// Il puntatore non è più sulla pagina.
    Leave,
    Press(Button, Point),
    Release(Button, Point),
    /// Rotellina in pixel: positivi verso l'alto e verso sinistra.
    Scroll(Point, Point),
    KeyDown(Key, Modifiers),
    KeyUp(Key, Modifiers),
    /// Copia il testo scelto: se c'è, arriva con [`Event::Copied`].
    Copy,
    Cut,
    /// Incolla questo testo, che la pagina non può avere in altri modi.
    Paste(String),
    /// Risposta a [`Event::Ask`].
    Answer(u32, Answer),
    /// Il motore risponde con [`Event::Alive`] e lo stesso numero, appena finisce ciò che sta facendo.
    Ping(u32),
    /// L'immagine è stata copiata: il motore può scrivere la successiva.
    Taken,
    /// Comincia a rispondere a [`Event::Request`].
    Respond {
        request: u32,
        status: u16,
        headers: Vec<Header>,
    },
    /// Parte successiva di una risposta, al massimo [`MAX_PART`] byte.
    Part(u32, Vec<u8>),
    /// La risposta è completa.
    Complete(u32),
    /// La risorsa non si può avere, o la risposta si è interrotta.
    Refuse(u32),
    /// La pagina di [`Event::Visit`] può partire.
    Go(u32),
    /// Come [`Command::Open`], per un collegamento premuto nella pagina di un altro sito, che era in un altro motore.
    Follow(String),
    /// L'utente è passato alla pagina di un altro motore, e può tornare a questa: intanto non deve farsi sentire.
    Rest,
    /// Sostituisce i cookie di questo sito, nella forma di [`Event::Cookies`]. Vale da subito.
    Cookies(String, String),
    /// Una connessione che riguarda la rete, e non la pagina.
    Link(u32, Reply),
    /// Il motore risponde con [`Event::Sites`].
    Sites,
    /// Elimina le tracce del sito con questo nome, o di tutti.
    Forget(Option<String>, Traces),
    /// Risposta a [`Event::Download`]: il file si vuole, oppure non serve o non serve più. Dopo un no non ne arriva altro.
    Download(u32, bool),
    /// Nomi dei siti che possono mostrare notifiche senza chiederlo di nuovo. Vale solo per le pagine cifrate.
    Trust(Vec<String>),
    /// Che cosa fermare delle richieste che una pagina fa ad altri siti: vedere `Rules` in `browser/nova-web-shield`. Senza,
    /// partono tutte.
    Shield {
        /// Al massimo [`MAX_KINDS`].
        kinds: u8,
        /// Siti le cui pagine possono chiedere tutto, al massimo [`MAX_SITES`].
        allowed: Vec<String>,
    },
    /// Rimette i cookie arrivati con [`Event::Cookies`] da un motore precedente, di un gruppo o dell'altro. Ha senso prima
    /// della prima pagina.
    Restore(String),
    /// Parte successiva di ciò che è arrivato con [`Event::Programs`] da un motore precedente. L'ultima è vuota. Il motore non
    /// ne ha bisogno, ma senza li prepara di nuovo.
    Programs(Vec<u8>),
    /// Istanti di questo suono usciti finora.
    Heard(u32, u64),
    /// L'utente ha chiuso la finestra. Il motore manda un'ultima volta [`Event::Cookies`], se sono cambiati, e finisce.
    Finish,
}

/// Ciò che il browser comunica su una connessione chiesta con [`Request::Connect`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// È pronta. Se è cifrata, il server ha dimostrato di essere quello chiesto.
    Connected { is_multiplexed: bool },
    /// Byte arrivati, al massimo [`MAX_PART`].
    Data(Vec<u8>),
    /// Questi byte sono partiti: se ne possono mandare altrettanti.
    Sent(u32),
    /// Il server ha finito. Si può ancora inviare.
    Ended,
    /// Non c'è, o non c'è più.
    Broken,
    /// L'ha interrotta l'utente: non va chiesta di nuovo.
    Stopped,
    /// Non si è aperta, perché ce n'è già una più recente che basta.
    Useless,
}

/// Ciò che il motore chiede su una connessione. I numeri non si ripetono.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Connect {
        host: String,
        port: u16,
        /// Il browser la cifra, e verifica che il server sia `host`.
        is_encrypted: bool,
        /// Il server può scegliere HTTP/2.
        can_multiplex: bool,
    },
    /// Byte da inviare, al massimo [`MAX_PART`].
    Data(Vec<u8>),
    /// Questi byte sono stati letti: ne possono arrivare altrettanti.
    Read(u32),
    /// Non ci sono altri byte da inviare.
    Finish,
    /// Non serve più.
    Close,
}

/// Dal motore al browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Il motore è pronto per la prima pagina.
    Ready,
    /// Gli eventi che seguono riguardano questa scheda, tranne [`Event::Alive`], [`Event::Failed`], [`Event::Cancel`],
    /// [`Event::Withdraw`], [`Event::Sites`], [`Event::Cookies`], [`Event::Programs`], [`Event::Sound`], [`Event::Hush`] e
    /// [`Event::Link`].
    Tab(u32),
    /// Una pagina della scheda ne ha aperta un'altra con questo numero, da [`OWN_TABS`] in poi, dopo un'azione dell'utente.
    Opened(u32),
    /// La scheda si è chiusa da sé. Il browser risponde con [`Command::Close`].
    Closed,
    Alive(u32),
    /// La memoria condivisa contiene un'immagine di questa dimensione.
    Image(Size),
    Title(String),
    /// Una pagina comincia ad arrivare.
    Loading,
    Cursor(Cursor),
    /// Testo copiato dalla pagina. Può arrivare anche se nessuno lo ha chiesto.
    Copied(String),
    /// La pagina attende una risposta, e intanto può essere ferma.
    Ask(u32, Question),
    /// La risposta non serve più.
    Withdraw(u32),
    /// Indirizzo della pagina mostrata, e se si può tornare indietro o andare avanti.
    Address {
        address: String,
        has_back: bool,
        has_forward: bool,
    },
    /// La pagina e le sue risorse sono arrivate.
    Loaded,
    /// Una risorsa da scaricare. Il motore non può farlo da sé.
    Request {
        request: u32,
        /// È una pagina intera, non una sua parte.
        is_page: bool,
        method: String,
        address: String,
        headers: Vec<Header>,
    },
    /// La risposta a questa richiesta non serve più.
    Cancel(u32),
    /// La pagina si è interrotta. Il motore può aprirne un'altra.
    Crashed(String),
    /// Una pagina intera va chiesta a un sito, con le connessioni di [`Event::Link`]. Non parte finché il browser non risponde con
    /// [`Command::Go`], oppure con [`Command::Refuse`]: allora resta quella di prima.
    Visit {
        request: u32,
        address: String,
        /// La può chiedere anche un altro motore: non invia dati, e nessun'altra pagina la controlla.
        can_move: bool,
    },
    /// Una richiesta della pagina a questo server non è partita, per [`Command::Shield`].
    Blocked(String),
    /// L'utente sta per scrivere una password nella pagina.
    Password,
    /// La pagina intera a questo indirizzo non è arrivata.
    Failed(String),
    Link(u32, Request),
    /// Parte successiva di un suono, al massimo [`MAX_PART`] byte: istanti di [`SOUND_FRAME`] byte, [`SOUND_RATE`] al secondo.
    /// Un numero nuovo comincia un suono nuovo, che si sente insieme agli altri. Il browser risponde con [`Command::Heard`]
    /// mentre esce.
    Sound(u32, Vec<u8>),
    /// Questo suono è finito. Ciò che non è ancora uscito non serve, e il numero non torna.
    Hush(u32),
    /// I siti che hanno lasciato qualcosa, al massimo [`MAX_SITES`].
    Sites(Vec<Site>),
    /// Un sito ha risposto con un file da salvare e non con una pagina: quella di prima resta. Il motore non lo legge finché il
    /// browser non lo vuole. I numeri non si ripetono.
    Download {
        number: u32,
        /// Scheda che lo ha chiesto.
        tab: u32,
        /// Server da cui arriva.
        host: String,
        /// Proposto dal sito: può contenere qualunque cosa. Vuoto se manca.
        name: String,
        /// Byte del file, se il sito lo dice.
        length: Option<u64>,
    },
    /// Parte successiva di un file, al massimo [`MAX_PART`] byte.
    Piece(u32, Vec<u8>),
    /// Esito di [`Command::Find`]: posizione di quello selezionato, da 1, e quanti sono. Entrambi 0 se non ce n'è.
    Found(u32, u32),
    /// Parte successiva, al massimo [`MAX_PART`] byte, dei programmi con cui il motore disegna, preparati per questo computer.
    /// L'ultima è vuota. Arrivano prima di ogni pagina, oppure non arrivano.
    Programs(Vec<u8>),
    /// I cookie dei siti sono cambiati. Il browser non li interpreta: può solo ridarli con [`Command::Restore`].
    Cookies {
        /// Quanti [`Command::Cookies`] comprendono.
        known: u32,
        /// Hanno una scadenza, e restano anche dopo la chiusura del browser.
        lasting: String,
        /// Finiscono con il browser.
        passing: String,
    },
    /// Il file è completo, oppure si è interrotto.
    Downloaded(u32, bool),
    /// La pagina vuole mostrare una notifica. Chi la riceve controlla se può.
    Notify {
        title: String,
        text: String,
    },
}

#[cfg(test)]
mod tests;
