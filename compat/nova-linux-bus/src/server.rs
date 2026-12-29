//! Connessione di un programma: l'accesso, le richieste al bus e quelle al portale.

use alloc::string::String;
use alloc::vec::Vec;

use nova_linux_abi::Dialog;

use crate::message::{self, Message, Sent};
use crate::portal::{self, CHOOSER, Filters, REQUEST, Wish};
use crate::wire::{Reader, Writer};

const BUS: &str = "org.freedesktop.DBus";
const PEER: &str = "org.freedesktop.DBus.Peer";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Nome del programma sul bus.
const PROGRAM: &str = ":1.1";
/// Nome del portale: chi ne attende i segnali controlla che vengano da lui.
const PORTAL: &str = ":1.0";
/// Un bus vero ne ha uno per ogni avvio. Qui non serve a distinguerlo.
const IDENTIFIER: &str = "4e4f5641204f53000000000000000001";
/// Una riga dell'accesso.
const MAX_LINE: usize = 1024;
/// Finestre aperte insieme.
const MAX_DIALOGS: usize = 4;

const UNKNOWN: &str = "org.freedesktop.DBus.Error.UnknownMethod";
const ABSENT: &str = "org.freedesktop.DBus.Error.ServiceUnknown";
const NO_OWNER: &str = "org.freedesktop.DBus.Error.NameHasNoOwner";
const INVALID: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const NO_PROPERTY: &str = "org.freedesktop.DBus.Error.UnknownProperty";
const FULL: &str = "org.freedesktop.DBus.Error.LimitsExceeded";

/// Come finisce una richiesta al portale.
const CHOSEN: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

/// Apre la finestra con cui l'utente sceglie un file.
pub trait Chooser {
    type Pending: Pending;

    /// `None` se il programma non può averla.
    fn choose(&self, dialog: &Dialog) -> Option<Self::Pending>;
}

/// Finestra aperta.
pub trait Pending {
    /// Il percorso scelto, come lo vede il programma, o niente se l'utente ha rinunciato. Assente finché non decide.
    fn path(&self) -> Option<Option<String>>;
}

/// Connessione di un programma.
pub struct Server<C: Chooser> {
    chooser: C,
    input: Vec<u8>,
    output: Vec<u8>,
    stage: Stage,
    serial: u32,
    /// Richieste in attesa dell'utente, con il percorso a cui rispondere e i gruppi di file proposti.
    dialogs: Vec<(String, Filters, C::Pending)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Il primo byte, che è sempre zero.
    Start,
    /// L'accesso, una riga alla volta.
    Entering,
    Open,
    Broken,
}

/// Risposta a una richiesta: il tipo e il contenuto, oppure il nome dell'errore.
type Answer = Result<(&'static str, Writer), &'static str>;

fn empty() -> Answer {
    Ok(("", Writer::default()))
}

fn number(value: u32) -> Answer {
    let mut body = Writer::default();
    body.number(value);
    Ok(("u", body))
}

fn text(kind: &'static str, value: &str) -> Answer {
    let mut body = Writer::default();
    body.text(value);
    Ok((kind, body))
}

fn owner(name: &str) -> Option<&'static str> {
    match name {
        BUS => Some(BUS),
        portal::NAME | PORTAL => Some(PORTAL),
        PROGRAM => Some(PROGRAM),
        _ => None,
    }
}

/// Le richieste al bus stesso.
fn bus(message: &Message<'_>) -> Answer {
    let argument = || Reader::new(message.body).text().ok_or(INVALID);
    match message.member {
        "Hello" => text("s", PROGRAM),
        // Il programma riceve solo i segnali del portale, che lo riguardano sempre.
        "AddMatch" | "RemoveMatch" => empty(),
        "GetId" => text("s", IDENTIFIER),
        "RequestName" | "ReleaseName" => number(1),
        "StartServiceByName" => owner(argument()?).map_or(Err(ABSENT), |_| number(2)),
        "GetNameOwner" => owner(argument()?).map_or(Err(NO_OWNER), |name| text("s", name)),
        "NameHasOwner" => {
            let (_, body) = number(owner(argument()?).is_some().into())?;
            Ok(("b", body))
        }
        "ListNames" => {
            let mut body = Writer::default();
            body.list(b's', |body| {
                for name in [BUS, portal::NAME, PORTAL, PROGRAM] {
                    body.text(name);
                }
            });
            Ok(("as", body))
        }
        _ => Err(UNKNOWN),
    }
}

/// La versione del portale, che è la sua sola proprietà.
fn properties(message: &Message<'_>) -> Answer {
    let mut reader = Reader::new(message.body);
    let interface = reader.text().ok_or(INVALID)?;
    if interface != CHOOSER {
        return Err(NO_PROPERTY);
    }
    let mut body = Writer::default();
    match message.member {
        "Get" => {
            if reader.text().ok_or(INVALID)? != "version" {
                return Err(NO_PROPERTY);
            }
            body.signature("u");
            body.number(portal::VERSION);
            Ok(("v", body))
        }
        "GetAll" => {
            body.list(b'{', |body| {
                body.align(8);
                body.text("version");
                body.signature("u");
                body.number(portal::VERSION);
            });
            Ok(("a{sv}", body))
        }
        _ => Err(UNKNOWN),
    }
}

impl<C: Chooser> Server<C> {
    pub fn new(chooser: C) -> Self {
        Self {
            chooser,
            input: Vec::new(),
            output: Vec::new(),
            stage: Stage::Start,
            serial: 0,
            dialogs: Vec::new(),
        }
    }

    /// Byte inviati dal programma.
    pub fn receive(&mut self, data: &[u8]) {
        if self.is_broken() {
            return;
        }
        self.input.extend(data);
        let input = core::mem::take(&mut self.input);
        let mut rest = &input[..];
        while let Some(used) = self.advance(rest) {
            rest = &rest[used..];
        }
        if !self.is_broken() {
            self.input = rest.into();
        }
    }

    /// Esegue ciò con cui iniziano i dati, e dice quanti byte occupa. `None` se ne servono altri.
    fn advance(&mut self, data: &[u8]) -> Option<usize> {
        match self.stage {
            Stage::Start => {
                let is_right = *data.first()? == 0;
                self.stage = if is_right {
                    Stage::Entering
                } else {
                    Stage::Broken
                };
                Some(1)
            }
            Stage::Entering => {
                let Some(length) = data.windows(2).position(|end| end == b"\r\n") else {
                    if data.len() > MAX_LINE {
                        self.stage = Stage::Broken;
                    }
                    return None;
                };
                self.enter(&data[..length]);
                Some(length + 2)
            }
            Stage::Open => match message::length(data) {
                Ok(length) => {
                    let length = length?;
                    match Message::read(&data[..length]) {
                        Some(message) => self.execute(&message),
                        None => self.stage = Stage::Broken,
                    }
                    Some(length)
                }
                Err(_) => {
                    self.stage = Stage::Broken;
                    None
                }
            },
            Stage::Broken => None,
        }
    }

    /// Il programma è già riconosciuto: la presa è soltanto sua.
    fn enter(&mut self, line: &[u8]) {
        let is_external = line.strip_prefix(b"AUTH EXTERNAL");
        let answer: &[&str] = match line {
            b"BEGIN" => {
                self.stage = Stage::Open;
                return;
            }
            // Senza dire subito chi è, attende di poterlo fare.
            b"AUTH EXTERNAL" => &["DATA\r\n"],
            _ if is_external.is_some() || line.starts_with(b"DATA") => &["OK ", IDENTIFIER, "\r\n"],
            _ if line.starts_with(b"AUTH") => &["REJECTED EXTERNAL\r\n"],
            // Anche a chi vuole scambiare file aperti.
            _ => &["ERROR\r\n"],
        };
        self.output
            .extend(answer.iter().flat_map(|text| text.bytes()));
    }

    fn execute(&mut self, message: &Message<'_>) {
        if message.kind != message::CALL {
            return;
        }
        let Some(owner) = owner(message.destination) else {
            return self.answer(message, BUS, Err(ABSENT));
        };
        let mut opened = None;
        let answer = match (owner, message.interface, message.member) {
            (_, PEER, "Ping") => empty(),
            (_, PEER, "GetMachineId") => text("s", IDENTIFIER),
            (BUS, BUS | "", _) => bus(message),
            (PORTAL, PROPERTIES, _) => properties(message),
            (PORTAL, CHOOSER, member @ ("OpenFile" | "SaveFile")) => {
                match Wish::read(message, member == "SaveFile", message.serial) {
                    None => Err(INVALID),
                    Some(_) if self.dialogs.len() == MAX_DIALOGS => Err(FULL),
                    Some(wish) => text("o", &opened.insert(wish).path),
                }
            }
            (PORTAL, REQUEST, "Close") => {
                self.dialogs.retain(|(path, ..)| path != message.path);
                empty()
            }
            _ => Err(UNKNOWN),
        };
        self.answer(message, owner, answer);
        let Some(Wish {
            path,
            dialog,
            filters,
        }) = opened
        else {
            return;
        };
        match dialog.and_then(|dialog| self.chooser.choose(&dialog)) {
            Some(pending) => self.dialogs.push((path, filters, pending)),
            None => self.finish(&path, &filters, FAILED, None),
        }
    }

    fn answer(&mut self, message: &Message<'_>, sender: &str, answer: Answer) {
        if !message.wants_reply {
            return;
        }
        match answer {
            Ok((signature, body)) => {
                self.send(Sent::reply(message.serial), sender, signature, &body);
            }
            Err(name) => {
                let mut body = Writer::default();
                body.text("Non disponibile in NOVA OS");
                self.send(Sent::error(message.serial, name), sender, "s", &body);
            }
        }
    }

    fn send(&mut self, message: Sent<'_>, sender: &str, signature: &str, body: &Writer) {
        // Zero non è un numero valido.
        self.serial = self.serial.checked_add(1).unwrap_or(1);
        message.write(
            self.serial,
            sender,
            PROGRAM,
            signature,
            &body.0,
            &mut self.output,
        );
    }

    /// Dice al programma che cosa ha deciso l'utente.
    fn finish(&mut self, request: &str, filters: &Filters, result: u32, path: Option<&str>) {
        let mut body = Writer::default();
        body.number(result);
        body.list(b'{', |body| {
            if let Some(path) = path {
                body.align(8);
                body.text("uris");
                body.signature("as");
                body.list(b's', |body| body.text(&portal::address(path)));
                filters.write(path, body);
            }
        });
        let signal = Sent::signal(request, REQUEST, "Response");
        self.send(signal, PORTAL, "ua{sv}", &body);
    }

    /// Consegna le scelte dell'utente. Restituisce `true` se ce ne sono.
    pub fn update(&mut self) -> bool {
        let mut finished = Vec::new();
        self.dialogs.retain_mut(|(request, filters, pending)| {
            let Some(path) = pending.path() else {
                return true;
            };
            finished.push((core::mem::take(request), core::mem::take(filters), path));
            false
        });
        for (request, filters, path) in &finished {
            let result = if path.is_some() { CHOSEN } else { CANCELLED };
            self.finish(request, filters, result, path.as_deref());
        }
        !finished.is_empty()
    }

    /// Le finestre aperte, da attendere.
    pub fn dialogs(&self) -> impl Iterator<Item = &C::Pending> {
        self.dialogs.iter().map(|(.., pending)| pending)
    }

    /// Al massimo `limit` byte da inviare al programma.
    pub fn take_output(&mut self, limit: usize) -> Vec<u8> {
        self.output.drain(..limit.min(self.output.len())).collect()
    }

    #[must_use]
    pub fn has_output(&self) -> bool {
        !self.output.is_empty()
    }

    /// Il programma ha inviato qualcosa di errato: la connessione è finita.
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.stage == Stage::Broken
    }
}
