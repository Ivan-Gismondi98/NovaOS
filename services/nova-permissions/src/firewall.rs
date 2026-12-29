//! Regole del firewall e reti private.
//!
//! Una regola può soltanto bloccare: l'ordine non conta e due regole non possono contraddirsi. Che cosa può
//! usare la rete lo decidono i permessi, e una regola toglie qualcosa a ciò che concedono.
//!
//! Una rete è pubblica finché un amministratore non la indica come privata. In una rete pubblica gli altri
//! computer non raggiungono le applicazioni, nemmeno quelle con il permesso di ricevere connessioni.
//!
//! Il file contiene una riga per ogni elemento, e le regole hanno la stessa forma nei messaggi:
//!
//! ```text
//! nova-firewall 1
//! privata 02:00:00:00:00:01
//! blocca standard/editor uscita * tcp 192.0.2.0/24 80-443
//! blocca * ingresso pubblica * * *
//! nomi 9.9.9.9 dns.esempio.it
//! ```
//!
//! L'ultima indica il server cifrato a cui chiedere gli indirizzi dei nomi. Senza, si usa quello indicato dalla rete.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Display, Formatter, Write};
use core::net::{IpAddr, Ipv4Addr, SocketAddr};

use nova_supervision::{MAX_NAME, is_valid_name};

use crate::policy::Profile;

pub const MAX_RULES: usize = 256;
pub const MAX_NETWORKS: usize = 64;
/// Byte di una regola scritta: profilo e nome, più tutti gli altri campi nella forma più lunga.
pub const MAX_RULE: usize = MAX_NAME + 104;
const HEADER: &str = "nova-firewall 1";
const NETWORK: &str = "privata ";
const RULE: &str = "blocca ";
const NAMES: &str = "nomi ";
/// Byte del nome di un server.
pub const MAX_SERVER_NAME: usize = 80;
/// Indica che un campo non limita la regola.
const ANY: &str = "*";

/// Quanto ci si fida della rete a cui il computer è collegato.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Public,
    Private,
}

/// Indirizzo della scheda del router, da cui si riconosce una rete. Chi lo conosce può imitarlo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Router(pub [u8; 6]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Inizia l'applicazione.
    Outgoing,
    /// Iniziano gli altri.
    Incoming,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Tcp,
    Udp,
}

/// Indirizzi con gli stessi primi bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    first: IpAddr,
    prefix: u8,
}

/// Server cifrato a cui chiedere gli indirizzi dei nomi. Si indica con l'indirizzo, perché per raggiungerlo non serva
/// tradurre un nome, e con il nome che il suo certificato deve avere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameServer {
    pub address: IpAddr,
    pub name: String,
}

/// Applicazione con il suo profilo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub profile: Profile,
    pub name: String,
}

/// Traffico da bloccare. Un campo assente vale per qualsiasi valore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// Senza, la regola vale anche per le parti del sistema.
    pub application: Option<Subject>,
    pub direction: Direction,
    pub place: Option<Place>,
    pub transport: Option<Transport>,
    /// Indirizzi degli altri computer.
    pub remote: Option<Range>,
    /// Porte di chi riceve: dell'altro computer in uscita, di questo in ingresso.
    pub ports: Option<(u16, u16)>,
}

/// Connessione o messaggio da controllare.
#[derive(Clone, Copy, Debug)]
pub struct Traffic<'a> {
    /// `None` per le parti del sistema.
    pub application: Option<&'a Subject>,
    pub direction: Direction,
    pub place: Place,
    pub transport: Transport,
    pub remote: SocketAddr,
    /// Porta di questo computer.
    pub local: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Una regola che vale almeno altrettanto a lungo blocca già lo stesso traffico.
    Covered,
    Limit,
    NotFound,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::Public => "pubblica",
            Self::Private => "privata",
        }
    }
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Self::Outgoing => "uscita",
            Self::Incoming => "ingresso",
        }
    }
}

impl Transport {
    fn name(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

impl Range {
    /// `None` se `prefix` supera i bit dell'indirizzo, o se questo non è il primo.
    #[must_use]
    pub fn new(first: IpAddr, prefix: u8) -> Option<Self> {
        let first = first.to_canonical();
        let length = if first.is_ipv4() { 32 } else { 128 };
        let range = Self { first, prefix };
        (prefix <= length && range.masked(first) == Some(bits(first))).then_some(range)
    }

    /// I bit che contano di un indirizzo, se è dello stesso tipo.
    fn masked(&self, address: IpAddr) -> Option<u128> {
        if address.is_ipv4() != self.first.is_ipv4() {
            return None;
        }
        let shift = 128 - u32::from(self.prefix);
        Some(bits(address) & u128::MAX.checked_shl(shift).unwrap_or(0))
    }

    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        let is_inside = |address| self.masked(address) == Some(bits(self.first));
        let address = address.to_canonical();
        is_inside(address) || translated(address).is_some_and(is_inside)
    }

    fn covers(&self, other: &Self) -> bool {
        self.prefix <= other.prefix && self.masked(other.first) == Some(bits(self.first))
    }

    fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = text.split_once('/')?;
        Self::new(address.parse().ok()?, number(prefix)?)
    }
}

impl Display for Range {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.first, self.prefix)
    }
}

/// I bit dell'indirizzo, a partire dal più significativo.
fn bits(address: IpAddr) -> u128 {
    match address {
        IpAddr::V4(address) => u128::from(address.to_bits()) << 96,
        IpAddr::V6(address) => address.to_bits(),
    }
}

/// Alcune reti raggiungono così gli indirizzi IPv4.
fn translated(address: IpAddr) -> Option<IpAddr> {
    let IpAddr::V6(address) = address else {
        return None;
    };
    let [0x64, 0xff9b, 0, 0, 0, 0, high, low] = address.segments() else {
        return None;
    };
    Some(Ipv4Addr::from(u32::from(high) << 16 | u32::from(low)).into())
}

/// Legge un numero nella sola forma in cui viene scritto.
fn number<T: core::str::FromStr>(text: &str) -> Option<T> {
    let is_plain = text.bytes().all(|byte| byte.is_ascii_digit());
    let is_plain = is_plain && (text.len() == 1 || !text.starts_with('0'));
    text.parse().ok().filter(|_| is_plain)
}

impl Router {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let mut address = [0; 6];
        for byte in &mut address {
            let part = parts.next()?;
            let is_plain = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
            if part.len() != 2 || !part.bytes().all(is_plain) {
                return None;
            }
            *byte = u8::from_str_radix(part, 16).ok()?;
        }
        parts.next().is_none().then_some(Self(address))
    }
}

impl Display for Router {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, f] = self.0;
        write!(formatter, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}")
    }
}

impl NameServer {
    /// Legge indirizzo e nome, separati da uno spazio. `None` se non indicano un server.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (address, name) = text.split_once(' ')?;
        let address = address.parse::<IpAddr>().ok()?.to_canonical();
        let is_label = |label: &str| {
            let is_known =
                |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
            (1..=63).contains(&label.len())
                && label.bytes().all(is_known)
                && !label.starts_with('-')
                && !label.ends_with('-')
        };
        // Un certificato non vale per un nome di una sola parte, e l'ultima non è mai un numero.
        let last = name.rsplit('.').next()?;
        let is_name = name.len() <= MAX_SERVER_NAME
            && name.contains('.')
            && name.split('.').all(is_label)
            && !last.bytes().all(|byte| byte.is_ascii_digit());
        let is_reachable =
            !address.is_unspecified() && !address.is_multicast() && !address.is_loopback();
        (is_name && is_reachable).then(|| Self {
            address,
            name: name.to_owned(),
        })
    }
}

impl Display for NameServer {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.address, self.name)
    }
}

/// Vero se il campo di una regola comprende tutto ciò che comprende quello di un'altra.
fn covers<T>(field: Option<&T>, other: Option<&T>, compare: impl Fn(&T, &T) -> bool) -> bool {
    field.is_none_or(|field| other.is_some_and(|other| compare(field, other)))
}

impl Rule {
    #[must_use]
    pub fn blocks(&self, traffic: &Traffic<'_>) -> bool {
        let port = match traffic.direction {
            Direction::Outgoing => traffic.remote.port(),
            Direction::Incoming => traffic.local,
        };
        let is_about = |subject: &Subject| traffic.application == Some(subject);
        self.direction == traffic.direction
            && self.application.as_ref().is_none_or(is_about)
            && self.place.is_none_or(|place| place == traffic.place)
            && self.transport.is_none_or(|kind| kind == traffic.transport)
            && self
                .remote
                .is_none_or(|range| range.contains(traffic.remote.ip()))
            && self
                .ports
                .is_none_or(|(first, last)| (first..=last).contains(&port))
    }

    /// Vero se blocca tutto ciò che blocca l'altra.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        self.direction == other.direction
            && covers(
                self.application.as_ref(),
                other.application.as_ref(),
                PartialEq::eq,
            )
            && covers(self.place.as_ref(), other.place.as_ref(), PartialEq::eq)
            && covers(
                self.transport.as_ref(),
                other.transport.as_ref(),
                PartialEq::eq,
            )
            && covers(self.remote.as_ref(), other.remote.as_ref(), Range::covers)
            && covers(self.ports.as_ref(), other.ports.as_ref(), |own, other| {
                own.0 <= other.0 && other.1 <= own.1
            })
    }

    /// Legge ciò che scrive [`Display`]. `None` se la forma è errata.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split(' ');
        let mut field = || fields.next().map(|field| (field != ANY).then_some(field));
        let rule = Self {
            application: match field()? {
                Some(subject) => Some(Subject::parse(subject)?),
                None => None,
            },
            direction: match field()?? {
                "uscita" => Direction::Outgoing,
                "ingresso" => Direction::Incoming,
                _ => return None,
            },
            place: match field()? {
                Some("pubblica") => Some(Place::Public),
                Some("privata") => Some(Place::Private),
                None => None,
                Some(_) => return None,
            },
            transport: match field()? {
                Some("tcp") => Some(Transport::Tcp),
                Some("udp") => Some(Transport::Udp),
                None => None,
                Some(_) => return None,
            },
            remote: match field()? {
                Some(range) => Some(Range::parse(range)?),
                None => None,
            },
            ports: match field()? {
                Some(ports) => {
                    let (first, last) = ports.split_once('-')?;
                    let (first, last) = (number(first)?, number(last)?);
                    if first > last {
                        return None;
                    }
                    Some((first, last))
                }
                None => None,
            },
        };
        fields.next().is_none().then_some(rule)
    }
}

impl Subject {
    fn parse(text: &str) -> Option<Self> {
        let (profile, name) = text.split_once('/')?;
        is_valid_name(name).then_some(Self {
            profile: Profile::from_name(profile)?,
            name: name.to_owned(),
        })
    }
}

impl Display for Rule {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match &self.application {
            Some(Subject { profile, name }) => write!(formatter, "{}/{name}", profile.name())?,
            None => formatter.write_str(ANY)?,
        }
        let place = self.place.map_or(ANY, Place::name);
        let transport = self.transport.map_or(ANY, Transport::name);
        write!(formatter, " {} {place} {transport} ", self.direction.name())?;
        match self.remote {
            Some(range) => write!(formatter, "{range} ")?,
            None => write!(formatter, "{ANY} ")?,
        }
        match self.ports {
            Some((first, last)) => write!(formatter, "{first}-{last}"),
            None => formatter.write_str(ANY),
        }
    }
}

/// Regole e reti private di questo computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Firewall {
    /// Con ogni regola, se vale anche dopo il prossimo avvio.
    rules: Vec<(Rule, bool)>,
    private: Vec<Router>,
    names: Option<NameServer>,
}

impl Firewall {
    #[must_use]
    pub fn rules(&self) -> &[(Rule, bool)] {
        &self.rules
    }

    #[must_use]
    pub fn private(&self) -> &[Router] {
        &self.private
    }

    /// Il server cifrato dei nomi, se un amministratore ne ha scelto uno.
    #[must_use]
    pub fn names(&self) -> Option<&NameServer> {
        self.names.as_ref()
    }

    pub fn set_names(&mut self, server: Option<NameServer>) {
        self.names = server;
    }

    /// Fiducia in una rete. Quella di cui non si conosce il router è pubblica.
    #[must_use]
    pub fn place(&self, router: Option<Router>) -> Place {
        if router.is_some_and(|router| self.private.contains(&router)) {
            Place::Private
        } else {
            Place::Public
        }
    }

    /// Vero se il traffico non deve passare. Non riguarda i collegamenti di questo computer con sé stesso.
    #[must_use]
    pub fn blocks(&self, traffic: &Traffic<'_>) -> bool {
        let is_exposed = traffic.application.is_some()
            && traffic.direction == Direction::Incoming
            && traffic.place == Place::Public;
        is_exposed || self.rules.iter().any(|(rule, _)| rule.blocks(traffic))
    }

    /// Aggiunge una regola e toglie quelle che rende inutili.
    pub fn add(&mut self, rule: Rule, is_permanent: bool) -> Result<(), Error> {
        let mut known = self.rules.iter();
        if known.any(|(known, lasts)| (*lasts || !is_permanent) && known.covers(&rule)) {
            return Err(Error::Covered);
        }
        let mut rules = self.rules.clone();
        rules.retain(|(known, lasts)| (*lasts && !is_permanent) || !rule.covers(known));
        if rules.len() >= MAX_RULES {
            return Err(Error::Limit);
        }
        rules.push((rule, is_permanent));
        self.rules = rules;
        Ok(())
    }

    pub fn remove(&mut self, rule: &Rule) -> Result<(), Error> {
        let before = self.rules.len();
        self.rules.retain(|(known, _)| known != rule);
        if self.rules.len() == before {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Sceglie la fiducia in una rete.
    pub fn set_place(&mut self, router: Router, place: Place) -> Result<(), Error> {
        self.private.retain(|known| *known != router);
        if place == Place::Private {
            if self.private.len() >= MAX_NETWORKS {
                return Err(Error::Limit);
            }
            self.private.push(router);
        }
        Ok(())
    }

    /// Contenuto del file: ciò che vale anche dopo il prossimo avvio.
    #[must_use]
    pub fn write(&self) -> String {
        let mut text = String::from(HEADER);
        text.push('\n');
        // Scrivere in una stringa non può fallire.
        for router in &self.private {
            let _ = writeln!(text, "{NETWORK}{router}");
        }
        for (rule, _) in self.rules.iter().filter(|(_, is_permanent)| *is_permanent) {
            let _ = writeln!(text, "{RULE}{rule}");
        }
        if let Some(server) = &self.names {
            let _ = writeln!(text, "{NAMES}{server}");
        }
        text
    }

    /// Legge il file. `None` indica che è alterato.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        // Senza l'ultimo fine riga il file è incompleto.
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != HEADER {
            return None;
        }
        let mut firewall = Self::default();
        for line in lines {
            if let Some(router) = line.strip_prefix(NETWORK) {
                let router = Router::parse(router)?;
                if firewall.private.contains(&router) {
                    return None;
                }
                firewall.set_place(router, Place::Private).ok()?;
            } else if let Some(server) = line.strip_prefix(NAMES) {
                if firewall.names.is_some() {
                    return None;
                }
                firewall.names = Some(NameServer::parse(server)?);
            } else {
                let rule = Rule::parse(line.strip_prefix(RULE)?)?;
                firewall.add(rule, true).ok()?;
            }
        }
        Some(firewall)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    const HOME: Router = Router([2, 0, 0, 0, 0, 0xab]);
    const FULL: &str = "standard/editor uscita pubblica tcp 192.0.2.0/24 80-443";
    const EMPTY: &str = "* ingresso * * * *";

    fn rule(text: &str) -> Rule {
        Rule::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn editor() -> Subject {
        Subject::parse("standard/editor").unwrap()
    }

    fn traffic<'a>(application: Option<&'a Subject>, remote: &str) -> Traffic<'a> {
        Traffic {
            application,
            direction: Direction::Outgoing,
            place: Place::Public,
            transport: Transport::Tcp,
            remote: remote.parse().unwrap(),
            local: 50000,
        }
    }

    #[test]
    fn a_rule_blocks_only_what_it_says() {
        let editor = editor();
        let rule = rule(FULL);
        let good = traffic(Some(&editor), "192.0.2.255:80");
        assert!(rule.blocks(&good));
        let other = Subject::parse("ristretto/editor").unwrap();
        for changed in [
            traffic(Some(&editor), "192.0.3.0:80"),
            traffic(Some(&editor), "192.0.2.1:79"),
            traffic(Some(&editor), "192.0.2.1:444"),
            traffic(Some(&editor), "[2001:db8::1]:80"),
            traffic(Some(&other), "192.0.2.1:80"),
            traffic(None, "192.0.2.1:80"),
            Traffic {
                direction: Direction::Incoming,
                local: 80,
                ..good
            },
            Traffic {
                place: Place::Private,
                ..good
            },
            Traffic {
                transport: Transport::Udp,
                ..good
            },
        ] {
            assert!(!rule.blocks(&changed), "{changed:?}");
        }
    }

    #[test]
    fn other_forms_of_an_address_are_the_same_address() {
        let rule = rule("* uscita * * 192.0.2.0/24 *");
        for remote in ["[::ffff:192.0.2.7]:80", "[64:ff9b::192.0.2.7]:80"] {
            assert!(rule.blocks(&traffic(None, remote)), "{remote}");
        }
        assert!(!rule.blocks(&traffic(None, "[64:ff9b::192.0.3.7]:80")));
        // Ogni indirizzo di un tipo, ma non dell'altro.
        let all = Rule::parse("* uscita * * ::/0 *").unwrap();
        assert!(all.blocks(&traffic(None, "[2001:db8::1]:80")));
        assert!(!all.blocks(&traffic(None, "192.0.2.7:80")));
    }

    #[test]
    fn applications_are_not_exposed_on_public_networks() {
        let editor = editor();
        let mut firewall = Firewall::default();
        assert_eq!(firewall.place(Some(HOME)), Place::Public);
        firewall.set_place(HOME, Place::Private).unwrap();
        firewall.set_place(HOME, Place::Private).unwrap();
        assert_eq!(firewall.private(), [HOME]);
        assert_eq!(firewall.place(Some(HOME)), Place::Private);
        assert_eq!(firewall.place(None), Place::Public);
        let incoming = Traffic {
            direction: Direction::Incoming,
            ..traffic(Some(&editor), "192.0.2.1:80")
        };
        assert!(firewall.blocks(&incoming));
        let private = Traffic {
            place: Place::Private,
            ..incoming
        };
        assert!(!firewall.blocks(&private));
        let system = Traffic {
            application: None,
            ..incoming
        };
        assert!(!firewall.blocks(&system));
        firewall.add(rule(EMPTY), false).unwrap();
        assert!(firewall.blocks(&private) && firewall.blocks(&system));
        assert!(!firewall.blocks(&traffic(Some(&editor), "192.0.2.1:80")));
        firewall.set_place(HOME, Place::Public).unwrap();
        assert_eq!(firewall.place(Some(HOME)), Place::Public);
    }

    #[test]
    fn rules_never_overlap_completely() {
        let mut firewall = Firewall::default();
        let narrow = rule(FULL);
        firewall.add(narrow.clone(), true).unwrap();
        assert_eq!(firewall.add(narrow.clone(), true), Err(Error::Covered));
        assert_eq!(firewall.add(narrow.clone(), false), Err(Error::Covered));
        // Una regola temporanea più ampia non toglie quella che resterà.
        let wide = rule("standard/editor uscita * tcp 192.0.0.0/16 1-1000");
        assert!(wide.covers(&narrow) && !narrow.covers(&wide));
        firewall.add(wide.clone(), false).unwrap();
        assert_eq!(firewall.rules().len(), 2);
        firewall.add(wide.clone(), true).unwrap();
        assert_eq!(firewall.rules(), [(wide.clone(), true)]);
        assert_eq!(firewall.remove(&narrow), Err(Error::NotFound));
        firewall.remove(&wide).unwrap();
        assert!(firewall.rules().is_empty());

        for port in 0..MAX_RULES {
            let text = alloc::format!("* uscita * * * {port}-{port}");
            firewall.add(rule(&text), true).unwrap();
        }
        let other = rule("* uscita * * * 9999-9999");
        assert_eq!(firewall.add(other, true), Err(Error::Limit));
        // Al posto delle altre c'è posto.
        firewall.add(rule("* uscita * * * *"), true).unwrap();
        assert_eq!(firewall.rules().len(), 1);
    }

    #[test]
    fn covering_agrees_with_blocking() {
        let texts = [
            FULL,
            EMPTY,
            "* uscita * * * *",
            "* uscita pubblica * * *",
            "* uscita * tcp * 80-80",
            "standard/editor uscita * * * *",
            "* uscita * * 192.0.2.7/32 *",
            "* uscita * * 0.0.0.0/0 0-65535",
            "* uscita * udp ::/0 *",
        ];
        let editor = editor();
        let mut samples = Vec::new();
        for application in [None, Some(&editor)] {
            for remote in ["192.0.2.7:80", "192.0.2.8:443", "[2001:db8::1]:80"] {
                let base = traffic(application, remote);
                for place in [Place::Public, Place::Private] {
                    for transport in [Transport::Tcp, Transport::Udp] {
                        samples.push(Traffic {
                            place,
                            transport,
                            ..base
                        });
                    }
                }
            }
        }
        for wide in texts.map(rule) {
            for narrow in texts.map(rule) {
                let is_inside = |sample| !narrow.blocks(sample) || wide.blocks(sample);
                if wide.covers(&narrow) {
                    assert!(samples.iter().all(is_inside), "{wide} e {narrow}");
                }
            }
            assert!(wide.covers(&wide));
        }
    }

    #[test]
    fn text_is_read_back() {
        let mut firewall = Firewall::default();
        firewall.set_place(HOME, Place::Private).unwrap();
        for text in [
            FULL,
            EMPTY,
            "sistema/a uscita privata udp 2001:db8::/32 0-0",
        ] {
            assert_eq!(rule(text).to_string(), text);
            firewall.add(rule(text), true).unwrap();
        }
        let server = NameServer::parse("9.9.9.9 dns.esempio.it").unwrap();
        firewall.set_names(Some(server.clone()));
        assert_eq!(
            server.to_string().parse(),
            Ok(String::from("9.9.9.9 dns.esempio.it"))
        );
        let text = firewall.write();
        assert_eq!(Firewall::parse(&text), Some(firewall.clone()));
        firewall.add(rule("* uscita * udp * *"), false).unwrap();
        assert_eq!(firewall.write(), text);
        assert_eq!(Firewall::parse(HEADER), None);

        let longest = Rule {
            application: Some(Subject {
                profile: Profile::Restricted,
                name: "a".repeat(MAX_NAME),
            }),
            direction: Direction::Incoming,
            place: Some(Place::Public),
            transport: Some(Transport::Tcp),
            remote: Range::new(IpAddr::from([0xffff_u16; 8]), 128),
            ports: Some((65535, 65535)),
        };
        assert!(longest.remote.is_some() && longest.to_string().len() <= MAX_RULE);
    }

    #[test]
    fn altered_text_is_refused() {
        for text in [
            "",
            "* uscita * * *",
            "* uscita * * * * *",
            "* * * * * *",
            "editor uscita * * * *",
            "standard/Editor uscita * * * *",
            "altro/editor uscita * * * *",
            "* uscita casa * * *",
            "* uscita * icmp * *",
            "* uscita * * 192.0.2.1/24 *",
            "* uscita * * 192.0.2.0/33 *",
            "* uscita * * 192.0.2.0/024 *",
            "* uscita * * 192.0.2.0 *",
            "* uscita * * ::1/64 *",
            "* uscita * * * 80",
            "* uscita * * * 443-80",
            "* uscita * * * +80-443",
            "* uscita * * * 80-65536",
            "* uscita * * * 80-443\n",
        ] {
            assert_eq!(Rule::parse(text), None, "{text}");
        }
        for line in [
            "privata 02:00:00:00:00",
            "privata 02:00:00:00:00:01:02",
            "privata 02:00:00:00:00:AB",
            "privata 2:0:0:0:0:1",
            "nomi 9.9.9.9",
            "nomi dns.esempio.it",
            "nomi 9.9.9.9 locale",
            "nomi 9.9.9.9 9.9.9.9",
            "nomi 9.9.9.9 Dns.esempio.it",
            "nomi 9.9.9.9 dns..it",
            "nomi 0.0.0.0 dns.esempio.it",
            "nomi 127.0.0.1 dns.esempio.it",
            "nomi 9.9.9.9 dns.esempio.it\nnomi 1.1.1.1 dns.esempio.it",
            "consenti * uscita * * * *",
            "blocca * uscita * * * *\nblocca * uscita * tcp * *",
            "privata 02:00:00:00:00:01\nprivata 02:00:00:00:00:01",
        ] {
            let text = alloc::format!("{HEADER}\n{line}\n");
            assert_eq!(Firewall::parse(&text), None, "{line}");
        }
    }
}
