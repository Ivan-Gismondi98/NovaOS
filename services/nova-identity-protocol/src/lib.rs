//! Protocollo del servizio di identità.
//!
//! Ogni canale dà un solo ruolo, che non può crescere: accesso, sessione o amministrazione. Chi
//! possiede il canale ha i diritti del ruolo, senza altre prove da presentare. **Protocollo
//! provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use core::time::Duration;

use nova_supervision::is_valid_name;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4944_0001;
/// Nome del servizio.
pub const SERVICE: &str = "identita";

/// Byte di una password.
pub const MAX_PASSWORD: usize = 128;
/// Caratteri di una password nuova.
pub const MIN_PASSWORD: usize = 8;
/// Numero dell'utente ospite, uguale in ogni sessione. I numeri degli altri partono da [`FIRST_ID`].
pub const GUEST: u32 = 1;
pub const FIRST_ID: u32 = 1000;
pub const GUEST_NAME: &str = "ospite";
/// Durata di un canale di amministrazione.
pub const ADMINISTRATION: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    /// Sessione temporanea, senza password.
    Guest,
    Standard,
    /// Può ottenere un canale di amministrazione, ripetendo la password.
    Administrator,
}

impl Role {
    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        [Self::Guest, Self::Standard, Self::Administrator]
            .into_iter()
            .find(|role| *role as u8 == byte)
    }
}

/// Prova di un accesso riuscito, o dell'autorizzazione di un amministratore, valida una sola volta e per poco tempo.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ticket(pub [u8; 16]);

impl core::fmt::Debug for Ticket {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // Non deve finire nei registri.
        formatter.write_str("Ticket")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Request<'a> {
    // Chi avvia il sistema.
    /// Chiede un canale di accesso, da consegnare al programma che chiede nome e password.
    ShareLogin,
    /// Apre la sessione di un accesso riuscito.
    Redeem(Ticket),
    /// Chiede quale amministratore ha autorizzato una scheda collegata a computer acceso.
    RedeemDevice(Ticket),
    /// Apre una sessione dell'utente ospite.
    OpenGuest,

    // Servizio dei pacchetti.
    /// Chiede quale amministratore ha autorizzato la modifica delle applicazioni.
    RedeemInstallation(Ticket),
    /// Come [`Self::RedeemInstallation`], per il biglietto di [`Self::AuthorizeDownload`]: chi l'ha chiesto non ha
    /// riscritto la password, quindi può installare ma non rimuovere.
    RedeemDownload(Ticket),

    // Servizio dei permessi.
    /// Chiede quale amministratore ha autorizzato la modifica del firewall.
    RedeemFirewall(Ticket),

    // Servizio dell'orologio.
    /// Chiede quale amministratore ha autorizzato la modifica di data e ora.
    RedeemClock(Ticket),
    /// Chiede quale amministratore ha autorizzato una configurazione della VPN.
    RedeemVpn(Ticket),

    // Canale di accesso.
    /// Chiede se esiste almeno un utente.
    Status,
    /// Crea il primo utente, amministratore. Vale solo se non ne esistono.
    SetUp {
        name: &'a str,
        password: &'a str,
    },
    LogIn {
        name: &'a str,
        password: &'a str,
    },

    /// Entra come ospite.
    LogInAsGuest,

    // Canale di una sessione.
    WhoAmI,
    /// Controlla la password, per esempio per togliere il blocco dello schermo.
    Verify {
        password: &'a str,
    },
    ChangePassword {
        old: &'a str,
        new: &'a str,
    },
    /// Chiede un canale di amministrazione, che scade dopo [`ADMINISTRATION`].
    Administer {
        password: &'a str,
    },
    /// Se per installare un'applicazione serve riscrivere la password. Risponde [`Reply::Answer`].
    AsksPassword,
    /// Come [`Self::AuthorizeInstallation`], senza password. Riesce solo a un amministratore che l'ha tolta con
    /// [`Self::SetAsksPassword`].
    AuthorizeDownload,

    // Canale di amministrazione.
    /// Chiede un biglietto da consegnare al servizio dei pacchetti, che lo cambia in
    /// [`Self::RedeemInstallation`].
    AuthorizeInstallation,
    /// Se chiedere la password a chi possiede il canale prima di installare un'applicazione. All'inizio si chiede.
    SetAsksPassword(bool),
    /// Come [`Self::AuthorizeInstallation`], per il servizio dei permessi e [`Self::RedeemFirewall`].
    AuthorizeFirewall,
    /// Come [`Self::AuthorizeInstallation`], per il servizio dell'orologio e [`Self::RedeemClock`].
    AuthorizeClock,
    /// Come [`Self::AuthorizeInstallation`], per il servizio della VPN e [`Self::RedeemVpn`].
    AuthorizeVpn,
    /// Chiede un canale da cui leggere il registro delle operazioni, con il protocollo di `nova-audit-log`.
    OpenLog,
    /// Come [`Self::AuthorizeInstallation`], per chi avvia il sistema e [`Self::RedeemDevice`].
    AuthorizeDevice,
    /// Utente alla posizione indicata, in ordine di numero.
    GetUser(u32),
    CreateUser {
        name: &'a str,
        password: &'a str,
        role: Role,
    },
    DeleteUser {
        name: &'a str,
    },
    SetRole {
        name: &'a str,
        role: Role,
    },
    SetPassword {
        name: &'a str,
        password: &'a str,
    },
    /// Gruppo alla posizione indicata, in ordine di numero.
    GetGroup(u32),
    CreateGroup {
        name: &'a str,
    },
    DeleteGroup {
        name: &'a str,
    },
    AddMember {
        group: &'a str,
        user: &'a str,
    },
    RemoveMember {
        group: &'a str,
        user: &'a str,
    },
    /// Chiede se un utente appartiene a un gruppo.
    IsMember {
        group: &'a str,
        user: &'a str,
    },
}

/// Le password non devono finire nei registri, quindi si vede solo il tipo.
impl core::fmt::Debug for Request<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Request({})", self.kind())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub id: u32,
    pub role: Role,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    /// Con un canale.
    Shared,
    /// Sessione aperta, con il suo canale.
    Session(User),
    Ticket(Ticket),
    /// Risposta a una domanda.
    Answer(bool),
    User(User),
    Group {
        id: u32,
        name: String,
    },
    Refused(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Nome o password errati, senza dire quale.
    Wrong,
    /// Troppi tentativi: riprovare dopo questi secondi.
    Blocked(u32),
    /// Il canale non dà questo diritto, oppure è scaduto.
    Denied,
    Exists,
    NotFound,
    /// Nome non valido o riservato.
    Name,
    /// Password nuova troppo corta, troppo lunga o uguale al nome.
    Password,
    /// Resterebbero utenti senza un amministratore.
    LastAdministrator,
    /// Troppi utenti, gruppi o sessioni.
    Limit,
    /// Richiesta non valida.
    Request,
    /// Il processore non offre numeri casuali o la memoria è esaurita.
    Unavailable,
}

const REFUSALS: [Refusal; 11] = [
    Refusal::Wrong,
    Refusal::Blocked(0),
    Refusal::Denied,
    Refusal::Exists,
    Refusal::NotFound,
    Refusal::Name,
    Refusal::Password,
    Refusal::LastAdministrator,
    Refusal::Limit,
    Refusal::Request,
    Refusal::Unavailable,
];

/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 2 + 2 * (1 + MAX_PASSWORD);

/// Scrive in ordine i campi di un messaggio.
struct Writer<'b> {
    buffer: &'b mut [u8],
    length: usize,
}

impl Writer<'_> {
    fn bytes(&mut self, data: &[u8]) -> Option<()> {
        let end = self.length + data.len();
        self.buffer.get_mut(self.length..end)?.copy_from_slice(data);
        self.length = end;
        Some(())
    }

    fn number(&mut self, number: u32) -> Option<()> {
        self.bytes(&number.to_le_bytes())
    }

    fn text(&mut self, text: &str) -> Option<()> {
        if text.len() > MAX_PASSWORD {
            return None;
        }
        self.bytes(&[text.len() as u8])?;
        self.bytes(text.as_bytes())
    }

    fn user(&mut self, user: &User) -> Option<()> {
        self.number(user.id)?;
        self.bytes(&[user.role as u8])?;
        self.text(&user.name)
    }
}

/// Legge in ordine i campi di un messaggio.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (data, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*data)
    }

    fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn role(&mut self) -> Option<Role> {
        let [role] = self.bytes()?;
        Role::from_byte(role)
    }

    fn password(&mut self) -> Option<&'a str> {
        let [length] = self.bytes()?;
        let length = usize::from(length);
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        let text = str::from_utf8(text).ok()?;
        (length <= MAX_PASSWORD).then_some(text)
    }

    /// Un nome che non segue le regole non può indicare nessuno: per il chiamante è una richiesta
    /// come le altre, a cui il servizio risponde con [`Refusal::Name`] o [`Refusal::Wrong`].
    fn name(&mut self) -> Option<&'a str> {
        self.password()
    }

    fn user(&mut self) -> Option<User> {
        let (id, role) = (self.number()?, self.role()?);
        let name = self.name().filter(|name| is_valid_name(name))?;
        Some(User {
            id,
            role,
            name: name.into(),
        })
    }

    /// Il messaggio deve finire qui.
    fn end<T>(self, value: T) -> Option<T> {
        self.0.is_empty().then_some(value)
    }
}

impl<'a> Request<'a> {
    #[must_use]
    pub fn kind(&self) -> u32 {
        match self {
            Self::ShareLogin => 1,
            Self::Redeem(_) => 2,
            Self::OpenGuest => 3,
            Self::RedeemInstallation(_) => 4,
            Self::RedeemFirewall(_) => 5,
            Self::RedeemClock(_) => 6,
            Self::RedeemVpn(_) => 7,
            Self::RedeemDevice(_) => 8,
            Self::RedeemDownload(_) => 9,
            Self::Status => 10,
            Self::SetUp { .. } => 11,
            Self::LogIn { .. } => 12,
            Self::LogInAsGuest => 13,
            Self::WhoAmI => 20,
            Self::Verify { .. } => 21,
            Self::ChangePassword { .. } => 22,
            Self::Administer { .. } => 23,
            Self::AsksPassword => 24,
            Self::AuthorizeDownload => 25,
            Self::GetUser(_) => 30,
            Self::CreateUser { .. } => 31,
            Self::DeleteUser { .. } => 32,
            Self::SetRole { .. } => 33,
            Self::SetPassword { .. } => 34,
            Self::GetGroup(_) => 40,
            Self::CreateGroup { .. } => 41,
            Self::DeleteGroup { .. } => 42,
            Self::AddMember { .. } => 43,
            Self::RemoveMember { .. } => 44,
            Self::IsMember { .. } => 45,
            Self::AuthorizeInstallation => 50,
            Self::AuthorizeFirewall => 51,
            Self::AuthorizeClock => 52,
            Self::AuthorizeVpn => 53,
            Self::OpenLog => 60,
            Self::AuthorizeDevice => 54,
            Self::SetAsksPassword(_) => 55,
        }
    }

    /// Scrive la richiesta e ne restituisce la lunghezza, o `None` se un testo è troppo lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<usize> {
        let mut writer = Writer { buffer, length: 0 };
        match self {
            Self::ShareLogin
            | Self::OpenGuest
            | Self::Status
            | Self::AuthorizeInstallation
            | Self::AsksPassword
            | Self::AuthorizeDownload
            | Self::AuthorizeFirewall
            | Self::AuthorizeClock
            | Self::AuthorizeVpn
            | Self::OpenLog
            | Self::AuthorizeDevice
            | Self::LogInAsGuest
            | Self::WhoAmI => {}
            Self::Redeem(Ticket(ticket))
            | Self::RedeemInstallation(Ticket(ticket))
            | Self::RedeemDownload(Ticket(ticket))
            | Self::RedeemFirewall(Ticket(ticket))
            | Self::RedeemClock(Ticket(ticket))
            | Self::RedeemVpn(Ticket(ticket))
            | Self::RedeemDevice(Ticket(ticket)) => {
                writer.bytes(ticket)?;
            }
            Self::SetAsksPassword(asks) => writer.bytes(&[u8::from(*asks)])?,
            Self::GetUser(index) | Self::GetGroup(index) => writer.number(*index)?,
            Self::Verify { password: text }
            | Self::Administer { password: text }
            | Self::DeleteUser { name: text }
            | Self::CreateGroup { name: text }
            | Self::DeleteGroup { name: text } => writer.text(text)?,
            Self::SetUp {
                name: a,
                password: b,
            }
            | Self::LogIn {
                name: a,
                password: b,
            }
            | Self::ChangePassword { old: a, new: b }
            | Self::SetPassword {
                name: a,
                password: b,
            }
            | Self::AddMember { group: a, user: b }
            | Self::RemoveMember { group: a, user: b }
            | Self::IsMember { group: a, user: b } => {
                writer.text(a)?;
                writer.text(b)?;
            }
            Self::CreateUser {
                name,
                password,
                role,
            } => {
                writer.bytes(&[*role as u8])?;
                writer.text(name)?;
                writer.text(password)?;
            }
            Self::SetRole { name, role } => {
                writer.bytes(&[*role as u8])?;
                writer.text(name)?;
            }
        }
        Some(writer.length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let request = match kind {
            1 => Self::ShareLogin,
            2 => Self::Redeem(Ticket(reader.bytes()?)),
            3 => Self::OpenGuest,
            4 => Self::RedeemInstallation(Ticket(reader.bytes()?)),
            9 => Self::RedeemDownload(Ticket(reader.bytes()?)),
            5 => Self::RedeemFirewall(Ticket(reader.bytes()?)),
            6 => Self::RedeemClock(Ticket(reader.bytes()?)),
            7 => Self::RedeemVpn(Ticket(reader.bytes()?)),
            8 => Self::RedeemDevice(Ticket(reader.bytes()?)),
            10 => Self::Status,
            11 => Self::SetUp {
                name: reader.name()?,
                password: reader.password()?,
            },
            12 => Self::LogIn {
                name: reader.name()?,
                password: reader.password()?,
            },
            13 => Self::LogInAsGuest,
            20 => Self::WhoAmI,
            24 => Self::AsksPassword,
            25 => Self::AuthorizeDownload,
            21 => Self::Verify {
                password: reader.password()?,
            },
            22 => Self::ChangePassword {
                old: reader.password()?,
                new: reader.password()?,
            },
            23 => Self::Administer {
                password: reader.password()?,
            },
            30 => Self::GetUser(reader.number()?),
            31 => {
                let role = reader.role()?;
                Self::CreateUser {
                    name: reader.name()?,
                    password: reader.password()?,
                    role,
                }
            }
            32 => Self::DeleteUser {
                name: reader.name()?,
            },
            33 => {
                let role = reader.role()?;
                Self::SetRole {
                    name: reader.name()?,
                    role,
                }
            }
            34 => Self::SetPassword {
                name: reader.name()?,
                password: reader.password()?,
            },
            40 => Self::GetGroup(reader.number()?),
            41 => Self::CreateGroup {
                name: reader.name()?,
            },
            42 => Self::DeleteGroup {
                name: reader.name()?,
            },
            43 => Self::AddMember {
                group: reader.name()?,
                user: reader.name()?,
            },
            44 => Self::RemoveMember {
                group: reader.name()?,
                user: reader.name()?,
            },
            45 => Self::IsMember {
                group: reader.name()?,
                user: reader.name()?,
            },
            50 => Self::AuthorizeInstallation,
            55 => Self::SetAsksPassword(match reader.bytes()? {
                [0] => false,
                [1] => true,
                _ => return None,
            }),
            51 => Self::AuthorizeFirewall,
            52 => Self::AuthorizeClock,
            53 => Self::AuthorizeVpn,
            60 => Self::OpenLog,
            54 => Self::AuthorizeDevice,
            _ => return None,
        };
        reader.end(request)
    }
}

impl Reply {
    /// Scrive la risposta all'inizio di `buffer` e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8]) -> Option<(u32, usize)> {
        let mut writer = Writer { buffer, length: 0 };
        let kind = match self {
            Self::Done => 100,
            Self::Shared => 101,
            Self::Session(user) => {
                writer.user(user)?;
                102
            }
            Self::Ticket(Ticket(ticket)) => {
                writer.bytes(ticket)?;
                103
            }
            Self::Answer(answer) => {
                writer.bytes(&[u8::from(*answer)])?;
                104
            }
            Self::User(user) => {
                writer.user(user)?;
                105
            }
            Self::Group { id, name } => {
                writer.number(*id)?;
                writer.text(name)?;
                106
            }
            Self::Refused(refusal) => {
                let seconds = match refusal {
                    Refusal::Blocked(seconds) => *seconds,
                    _ => 0,
                };
                let index = REFUSALS.iter().position(|known| {
                    core::mem::discriminant(known) == core::mem::discriminant(refusal)
                })?;
                writer.bytes(&[index as u8])?;
                writer.number(seconds)?;
                107
            }
        };
        Some((kind, writer.length))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let reply = match kind {
            100 => Self::Done,
            101 => Self::Shared,
            102 => Self::Session(reader.user()?),
            103 => Self::Ticket(Ticket(reader.bytes()?)),
            104 => match reader.bytes()? {
                [0] => Self::Answer(false),
                [1] => Self::Answer(true),
                _ => return None,
            },
            105 => Self::User(reader.user()?),
            106 => Self::Group {
                id: reader.number()?,
                name: reader.name()?.into(),
            },
            107 => {
                let [index] = reader.bytes()?;
                let seconds = reader.number()?;
                Self::Refused(match REFUSALS.get(usize::from(index))? {
                    Refusal::Blocked(_) => Refusal::Blocked(seconds),
                    other => *other,
                })
            }
            _ => return None,
        };
        reader.end(reply)
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    #[test]
    fn requests_survive_the_round_trip() {
        let (name, password) = ("mario", "parola d'ordine è lunga");
        let long = "x".repeat(MAX_PASSWORD);
        let (group, user) = ("famiglia", "mario");
        let role = Role::Administrator;
        let requests = [
            Request::ShareLogin,
            Request::Redeem(Ticket([7; 16])),
            Request::OpenGuest,
            Request::RedeemInstallation(Ticket([8; 16])),
            Request::AuthorizeInstallation,
            Request::RedeemDownload(Ticket([10; 16])),
            Request::AsksPassword,
            Request::AuthorizeDownload,
            Request::SetAsksPassword(false),
            Request::SetAsksPassword(true),
            Request::RedeemFirewall(Ticket([6; 16])),
            Request::AuthorizeFirewall,
            Request::RedeemClock(Ticket([5; 16])),
            Request::AuthorizeClock,
            Request::RedeemVpn(Ticket([6; 16])),
            Request::AuthorizeVpn,
            Request::OpenLog,
            Request::RedeemDevice(Ticket([7; 16])),
            Request::AuthorizeDevice,
            Request::Status,
            Request::SetUp { name, password },
            Request::LogIn { name, password },
            Request::LogInAsGuest,
            Request::WhoAmI,
            Request::Verify { password },
            Request::ChangePassword {
                old: &long,
                new: &long,
            },
            Request::Administer { password },
            Request::GetUser(3),
            Request::CreateUser {
                name,
                password,
                role,
            },
            Request::DeleteUser { name },
            Request::SetRole { name, role },
            Request::SetPassword { name, password },
            Request::GetGroup(9),
            Request::CreateGroup { name: group },
            Request::DeleteGroup { name: group },
            Request::AddMember { group, user },
            Request::RemoveMember { group, user },
            Request::IsMember { group, user },
        ];
        for request in requests {
            let mut buffer = [0; MAX_LENGTH];
            let length = request.encode(&mut buffer).unwrap();
            let decoded = Request::decode(request.kind(), &buffer[..length]);
            assert_eq!(decoded, Some(request.clone()));
            assert_eq!(Request::decode(request.kind(), &buffer[..length + 1]), None);
            if length > 0 {
                assert_eq!(Request::decode(request.kind(), &buffer[..length - 1]), None);
            }
            assert!(!format!("{request:?}").contains("parola"));
        }
    }

    #[test]
    fn bad_requests_are_refused() {
        let long = "x".repeat(MAX_PASSWORD + 1);
        let request = Request::Verify { password: &long };
        assert_eq!(request.encode(&mut [0; MAX_LENGTH]), None);
        assert_eq!(Request::decode(99, b""), None);
        // Testo non UTF-8, lunghezza eccessiva, ruolo sconosciuto.
        assert_eq!(Request::decode(21, b"\x01\xff"), None);
        let mut data = [b'x'; 2 + MAX_PASSWORD];
        data[0] = MAX_PASSWORD as u8 + 1;
        assert_eq!(Request::decode(21, &data), None);
        assert_eq!(Request::decode(33, b"\x03\x01a"), None);
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let user = User {
            id: FIRST_ID,
            role: Role::Standard,
            name: "mario".into(),
        };
        let refusals = REFUSALS.map(Reply::Refused);
        let replies = [
            Reply::Done,
            Reply::Shared,
            Reply::Session(user.clone()),
            Reply::Ticket(Ticket([9; 16])),
            Reply::Answer(true),
            Reply::Answer(false),
            Reply::User(user),
            Reply::Group {
                id: 1001,
                name: "famiglia".into(),
            },
            Reply::Refused(Refusal::Blocked(30)),
        ];
        for reply in replies.into_iter().chain(refusals) {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut buffer).unwrap();
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &buffer[..length + 1]), None);
        }
        assert_eq!(Reply::decode(107, &[11, 0, 0, 0, 0]), None);
        assert_eq!(Reply::decode(1, b""), None);
    }
}
