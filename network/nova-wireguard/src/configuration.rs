//! File di configurazione, nella forma di `wg-quick`: quella che danno i fornitori di VPN.
//!
//! I comandi che il file può contenere non vengono mai eseguiti. Le voci sconosciute sono un
//! errore: ignorarle potrebbe togliere una protezione senza dirlo.

use core::fmt;
use core::net::{IpAddr, SocketAddr};

use crate::error::{Error, Problem};
use crate::keys::{PresharedKey, PrivateKey, PublicKey};
use crate::network::{Network, Networks, decimal};

/// Lunghezza massima di un file, in byte.
pub const MAX_LEN: usize = 64 * 1024;
/// Reti e indirizzi ammessi in ciascun elenco.
const MAX_LIST: usize = 1024;
/// La dimensione più piccola che ogni rete IPv4 deve accettare.
const MIN_MTU: u16 = 576;
/// Voci di `wg-quick` che eseguono comandi o cambiano impostazioni di Linux.
const IGNORED: [&str; 7] = [
    "PreUp",
    "PostUp",
    "PreDown",
    "PostDown",
    "SaveConfig",
    "Table",
    "FwMark",
];

/// Una VPN: questo computer e il server.
#[derive(Clone, Debug)]
pub struct Configuration {
    pub private_key: PrivateKey,
    /// Indirizzi di questo computer nella VPN.
    pub addresses: Vec<Network>,
    /// Server dei nomi da usare con la VPN attiva.
    pub dns: Vec<IpAddr>,
    pub mtu: Option<u16>,
    pub listen_port: Option<u16>,
    pub peer: Peer,
    /// Voci presenti nel file ma non applicate, da mostrare prima di accettarlo.
    pub ignored: Vec<Ignored>,
}

/// Il server.
#[derive(Clone, Debug)]
pub struct Peer {
    pub public_key: PublicKey,
    pub preshared_key: Option<PresharedKey>,
    pub allowed: Networks,
    pub endpoint: Endpoint,
    /// Ogni quanti secondi inviare un messaggio anche senza traffico.
    pub keepalive: Option<u16>,
}

/// Dove si trova il server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: Host,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Address(IpAddr),
    /// Da cercare con il DNS prima di collegarsi.
    Name(String),
}

/// Una voce non applicata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ignored {
    pub line: usize,
    pub setting: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Interface,
    Peer,
}

#[derive(Default)]
struct Draft {
    interface: bool,
    peer: bool,
    private_key: Option<PrivateKey>,
    addresses: Vec<Network>,
    dns: Vec<IpAddr>,
    mtu: Option<u16>,
    listen_port: Option<u16>,
    public_key: Option<PublicKey>,
    preshared_key: Option<Option<PresharedKey>>,
    allowed: Vec<Network>,
    endpoint: Option<Endpoint>,
    keepalive: Option<Option<u16>>,
    ignored: Vec<Ignored>,
}

impl Configuration {
    /// Legge un file. Il testo contiene la chiave segreta: spetta al chiamante azzerarlo.
    ///
    /// # Errors
    ///
    /// Il primo errore trovato, con la riga.
    pub fn parse(file: &[u8]) -> Result<Self, Error> {
        if file.len() > MAX_LEN {
            return Err(whole(Problem::TooLong));
        }
        // Alcuni programmi di Windows lo aggiungono all'inizio.
        let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file);
        let mut draft = Draft::default();
        let mut section = None;
        for (index, line) in file.split(|&byte| byte == b'\n').enumerate() {
            let number = index + 1;
            let at = |problem| Error {
                line: Some(number),
                problem,
            };
            // I commenti possono essere in un'altra codifica.
            let line = line.split(|&byte| byte == b'#').next().unwrap_or_default();
            let line = str::from_utf8(line).map_err(|_| at(Problem::NotText))?;
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                section = Some(draft.open(line).map_err(at)?);
                continue;
            }
            let (name, value) = line.split_once('=').ok_or(at(Problem::Syntax))?;
            let (name, value) = (name.trim(), value.trim());
            match section {
                Some(Section::Interface) => draft.interface(name, value, number),
                Some(Section::Peer) => draft.peer(name, value),
                None => Err(Problem::UnknownSetting),
            }
            .map_err(at)?;
        }
        draft.finish().map_err(whole)
    }

    /// Vero se, caduta la VPN, il resto della rete va fermato: ci passa tutto il traffico.
    #[must_use]
    pub fn carries_everything(&self) -> bool {
        self.peer.allowed.cover_all_ipv4() || self.peer.allowed.cover_all_ipv6()
    }
}

impl Draft {
    fn open(&mut self, line: &str) -> Result<Section, Problem> {
        if line.eq_ignore_ascii_case("[Interface]") {
            first(&mut self.interface, Problem::Repeated)?;
            Ok(Section::Interface)
        } else if line.eq_ignore_ascii_case("[Peer]") {
            first(&mut self.peer, Problem::SeveralPeers)?;
            Ok(Section::Peer)
        } else {
            Err(Problem::UnknownSection)
        }
    }

    fn interface(&mut self, name: &str, value: &str, line: usize) -> Result<(), Problem> {
        let is = |expected: &str| name.eq_ignore_ascii_case(expected);
        if is("PrivateKey") {
            let key = PrivateKey::parse(value).ok_or(Problem::InvalidKey)?;
            once(&mut self.private_key, key)
        } else if is("Address") {
            networks(&mut self.addresses, value)
        } else if is("DNS") {
            for part in value.split(',') {
                match part.trim().parse() {
                    Ok(address) => push(&mut self.dns, address)?,
                    // `wg-quick` ammette anche domini da aggiungere ai nomi brevi.
                    Err(_) if domain(part.trim()) => self.ignore(line, "DNS")?,
                    Err(_) => return Err(Problem::InvalidAddress),
                }
            }
            Ok(())
        } else if is("MTU") {
            let mtu = decimal(value).filter(|&mtu| mtu >= MIN_MTU);
            once(&mut self.mtu, mtu.ok_or(Problem::InvalidNumber)?)
        } else if is("ListenPort") {
            let port = decimal(value).ok_or(Problem::InvalidNumber)?;
            once(&mut self.listen_port, port)
        } else if let Some(setting) = IGNORED.into_iter().find(|setting| is(setting)) {
            self.ignore(line, setting)
        } else {
            Err(Problem::UnknownSetting)
        }
    }

    fn peer(&mut self, name: &str, value: &str) -> Result<(), Problem> {
        let is = |expected: &str| name.eq_ignore_ascii_case(expected);
        if is("PublicKey") {
            let key = PublicKey::parse(value).ok_or(Problem::InvalidKey)?;
            once(&mut self.public_key, key)
        } else if is("PresharedKey") {
            let key = PresharedKey::parse(value).ok_or(Problem::InvalidKey)?;
            once(&mut self.preshared_key, Some(key))
        } else if is("AllowedIPs") {
            networks(&mut self.allowed, value)
        } else if is("Endpoint") {
            let endpoint = endpoint(value).ok_or(Problem::InvalidEndpoint)?;
            once(&mut self.endpoint, endpoint)
        } else if is("PersistentKeepalive") {
            let seconds = if value.eq_ignore_ascii_case("off") {
                0
            } else {
                decimal(value).ok_or(Problem::InvalidNumber)?
            };
            once(
                &mut self.keepalive,
                Some(seconds).filter(|&seconds| seconds > 0),
            )
        } else {
            Err(Problem::UnknownSetting)
        }
    }

    fn ignore(&mut self, line: usize, setting: &'static str) -> Result<(), Problem> {
        push(&mut self.ignored, Ignored { line, setting })
    }

    fn finish(self) -> Result<Configuration, Problem> {
        let private_key = self.private_key.ok_or(Problem::Missing("PrivateKey"))?;
        let public_key = self.public_key.ok_or(Problem::Missing("PublicKey"))?;
        // Solo alcune chiavi pubbliche, scelte apposta, renderebbero prevedibile il segreto.
        if !private_key.agrees_with(&public_key) {
            return Err(Problem::InvalidKey);
        }
        if self.addresses.is_empty() {
            return Err(Problem::Missing("Address"));
        }
        if self.allowed.is_empty() {
            return Err(Problem::Missing("AllowedIPs"));
        }
        Ok(Configuration {
            private_key,
            addresses: self.addresses,
            dns: self.dns,
            mtu: self.mtu,
            listen_port: self.listen_port,
            peer: Peer {
                public_key,
                preshared_key: self.preshared_key.flatten(),
                allowed: Networks::new(self.allowed),
                endpoint: self.endpoint.ok_or(Problem::Missing("Endpoint"))?,
                keepalive: self.keepalive.flatten(),
            },
            ignored: self.ignored,
        })
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.host {
            Host::Address(address) => SocketAddr::new(*address, self.port).fmt(formatter),
            Host::Name(name) => write!(formatter, "{name}:{}", self.port),
        }
    }
}

const fn whole(problem: Problem) -> Error {
    Error {
        line: None,
        problem,
    }
}

fn first(seen: &mut bool, problem: Problem) -> Result<(), Problem> {
    if core::mem::replace(seen, true) {
        return Err(problem);
    }
    Ok(())
}

fn once<T>(target: &mut Option<T>, value: T) -> Result<(), Problem> {
    if target.is_some() {
        return Err(Problem::Repeated);
    }
    *target = Some(value);
    Ok(())
}

fn push<T>(list: &mut Vec<T>, value: T) -> Result<(), Problem> {
    if list.len() == MAX_LIST {
        return Err(Problem::TooMany);
    }
    list.push(value);
    Ok(())
}

fn networks(list: &mut Vec<Network>, value: &str) -> Result<(), Problem> {
    for part in value.split(',') {
        let network = Network::parse(part.trim()).ok_or(Problem::InvalidAddress)?;
        push(list, network)?;
    }
    Ok(())
}

fn endpoint(text: &str) -> Option<Endpoint> {
    let endpoint = if let Ok(address) = text.parse::<SocketAddr>() {
        Endpoint {
            host: Host::Address(address.ip()),
            port: address.port(),
        }
    } else {
        let (name, port) = text.rsplit_once(':')?;
        Endpoint {
            host: Host::Name(name.into()).valid()?,
            port: decimal(port)?,
        }
    };
    (endpoint.port != 0).then_some(endpoint)
}

impl Host {
    /// Un nome fatto solo di cifre e punti è un indirizzo sbagliato.
    fn valid(self) -> Option<Self> {
        let Self::Name(name) = &self else {
            return Some(self);
        };
        let numeric = |byte: u8| byte.is_ascii_digit() || byte == b'.';
        (domain(name) && !name.bytes().all(numeric)).then_some(self)
    }
}

/// Un nome che si può cercare con il DNS.
fn domain(name: &str) -> bool {
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    name.len() <= 253 && name.split('.').all(label)
}

#[cfg(test)]
mod tests;
