//! Server che riconosce un nome nascosto con Encrypted Client Hello, RFC 9849. `rustls` lo fa solo dalla parte di chi si
//! collega: qui si apre il saluto nascosto e lo si consegna a un suo server come se fosse arrivato in chiaro.
//!
//! Resta da dimostrare di averlo aperto, con otto byte nella risposta che dipendono da tutti gli altri. Il server risponde
//! quindi due volte allo stesso modo: la prima per calcolarli, la seconda con quei byte al loro posto. **Serve solo alle
//! prove**: per rispondere due volte allo stesso modo usa sempre la stessa chiave.

use std::cell::Cell;
use std::sync::{Arc, LazyLock};

use hkdf::Hkdf;
use rustls::crypto::hpke::{EncapsulatedSecret, Hpke, HpkePrivateKey, HpkePublicKey};
use rustls::crypto::{
    ActiveKeyExchange, CryptoProvider, GetRandomFailed, SecureRandom, SharedSecret,
    SupportedKxGroup,
};
use rustls::server::ServerConnection;
use rustls::version::TLS13;
use rustls::{CipherSuite, Error, NamedGroup, ServerConfig};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::tls::{Certificates, VALID};

/// Il nome visibile al posto di quello vero.
pub const PUBLIC: &str = VALID;
/// Numero della chiave pubblicata.
const KEY: u8 = 7;
/// L'estensione del saluto, e la versione delle chiavi.
const HIDDEN: u16 = 0xfe0d;
/// Estensioni che il saluto nascosto prende dall'altro.
const REPEATED: u16 = 0xfd00;
/// Tipo di un messaggio TLS che contiene un accordo, e i byte che lo precedono.
const HANDSHAKE: u8 = 22;
const RECORD: usize = 5;
/// Tipo e lunghezza di un messaggio dell'accordo.
const HEADER: usize = 4;
/// Posto dei 32 byte casuali in un saluto o in una risposta, dopo la versione.
const RANDOM: std::ops::Range<usize> = HEADER + 2..HEADER + 34;
/// Byte della dimostrazione, gli ultimi di quelli casuali.
const PROOF: usize = 8;

static KEYS: LazyLock<(HpkePublicKey, HpkePrivateKey)> = LazyLock::new(keys);

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
fn keys() -> (HpkePublicKey, HpkePrivateKey) {
    suite().generate_key_pair().unwrap()
}

/// X25519, HKDF-SHA256 e AES-128-GCM, come quasi tutti i siti.
fn suite() -> &'static dyn Hpke {
    nova_tls::hiding_suites()[0]
}

/// Il valore preceduto dalla sua lunghezza, su due byte.
fn long(value: &[u8]) -> Vec<u8> {
    [&(value.len() as u16).to_be_bytes(), value].concat()
}

/// Una chiave come la pubblica il sito.
fn describe(key: &[u8]) -> Vec<u8> {
    let mut contents = vec![KEY, 0, 0x20];
    contents.extend(long(key));
    // Una sola cifratura, e nessun nome più lungo di 32 byte.
    contents.extend([0, 4, 0, 1, 0, 1, 32, PUBLIC.len() as u8]);
    contents.extend(PUBLIC.as_bytes());
    contents.extend([0, 0]);
    [&HIDDEN.to_be_bytes()[..], &long(&contents)].concat()
}

/// Le chiavi da pubblicare insieme agli indirizzi del sito.
#[must_use]
pub fn published() -> Vec<u8> {
    long(&describe(&KEYS.0.0))
}

/// Chiavi che il server ha smesso di usare.
#[must_use]
pub fn forgotten() -> Vec<u8> {
    long(&describe(&keys().0.0))
}

/// Legge un messaggio dall'inizio alla fine. `None` se è più corto del dovuto.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(part)
    }

    fn number(&mut self) -> Option<u16> {
        self.take(2)?.try_into().ok().map(u16::from_be_bytes)
    }

    fn short(&mut self) -> Option<&'a [u8]> {
        let length = self.take(1)?[0];
        self.take(length.into())
    }

    fn long(&mut self) -> Option<&'a [u8]> {
        let length = self.number()?;
        self.take(length.into())
    }
}

/// Un saluto diviso in parti, senza tipo e lunghezza.
struct Hello<'a> {
    /// Versione e byte casuali.
    start: &'a [u8],
    session: &'a [u8],
    /// Cifrature e compressioni, con le loro lunghezze.
    middle: Vec<u8>,
    extensions: Vec<(u16, &'a [u8])>,
}

impl<'a> Hello<'a> {
    fn read(reader: &mut Reader<'a>) -> Option<Self> {
        let start = reader.take(34)?;
        let session = reader.short()?;
        let mut middle = long(reader.long()?);
        let compressions = reader.short()?;
        middle.push(compressions.len() as u8);
        middle.extend(compressions);
        let mut list = Reader(reader.long()?);
        let mut extensions = Vec::new();
        while !list.0.is_empty() {
            extensions.push((list.number()?, list.long()?));
        }
        Some(Self {
            start,
            session,
            middle,
            extensions,
        })
    }

    fn find(&self, kind: u16) -> Option<&'a [u8]> {
        let mut extensions = self.extensions.iter();
        extensions
            .find(|(other, _)| *other == kind)
            .map(|(_, data)| *data)
    }

    /// Il nome dichiarato.
    fn name(&self) -> Option<String> {
        let mut list = Reader(Reader(self.find(0)?).long()?);
        list.take(1)?;
        String::from_utf8(list.long()?.into()).ok()
    }
}

/// Un saluto intero, con tipo e lunghezza, dal primo messaggio di chi si collega.
fn greeting(record: &[u8]) -> Option<&[u8]> {
    let mut reader = Reader(record);
    let (&[kind], _) = (reader.take(1)?, reader.take(2)?) else {
        return None;
    };
    let message = reader.long()?;
    (kind == HANDSHAKE && message.first() == Some(&1)).then_some(message)
}

/// Il nome che chiunque può leggere nel primo messaggio.
#[must_use]
pub fn visible_name(record: &[u8]) -> Option<String> {
    let message = greeting(record)?;
    Hello::read(&mut Reader(&message[HEADER..]))?.name()
}

/// Apre il saluto nascosto e lo riscrive per intero. `None` se non c'è, o se la chiave è un'altra.
fn open(record: &[u8]) -> Option<Vec<u8>> {
    let message = greeting(record)?.get(HEADER..)?;
    let outer = Hello::read(&mut Reader(message))?;
    let hidden = outer.find(HIDDEN)?;
    let mut reader = Reader(hidden);
    // Tipo zero: è il saluto visibile. Poi la cifratura e il numero della chiave.
    if reader.take(6)? != [0, 0, 1, 0, 1, KEY] {
        return None;
    }
    let secret = EncapsulatedSecret(reader.long()?.into());
    let payload = reader.long()?;
    // Il resto del saluto visibile è autenticato, con zeri al posto di ciò che è cifrato.
    let start = payload.as_ptr() as usize - message.as_ptr() as usize;
    let mut associated = message.to_vec();
    associated[start..start + payload.len()].fill(0);
    let info = [&b"tls ech\0"[..], &describe(&KEYS.0.0)].concat();
    let text = suite().open(&secret, &info, &associated, payload, &KEYS.1);
    let text = text.ok()?;
    let mut reader = Reader(&text);
    let inner = Hello::read(&mut reader)?;
    // Il riempimento non deve nascondere altro.
    if reader.0.iter().any(|byte| *byte != 0) || !inner.session.is_empty() {
        return None;
    }
    let mut extensions = Vec::new();
    let mut add = |kind: u16, data: &[u8]| {
        extensions.extend(kind.to_be_bytes());
        extensions.extend(long(data));
    };
    for (kind, data) in &inner.extensions {
        if *kind != REPEATED {
            add(*kind, data);
            continue;
        }
        let mut list = Reader(Reader(data).short()?);
        while !list.0.is_empty() {
            let kind = list.number()?;
            add(kind, outer.find(kind)?);
        }
    }
    let mut hello = inner.start.to_vec();
    hello.push(outer.session.len() as u8);
    hello.extend(outer.session);
    hello.extend(&inner.middle);
    hello.extend(long(&extensions));
    let length = (hello.len() as u32).to_be_bytes();
    Some([&[1], &length[1..], &hello].concat())
}

thread_local! {
    /// I byte casuali della prossima risposta.
    static NEXT: Cell<Option<[u8; 32]>> = const { Cell::new(None) };
}

/// Casuale, tranne la prima volta dopo aver scelto [`NEXT`].
#[derive(Debug)]
struct Chosen;

impl SecureRandom for Chosen {
    fn fill(&self, target: &mut [u8]) -> Result<(), GetRandomFailed> {
        if let Ok(target) = <&mut [u8; 32]>::try_from(&mut *target)
            && let Some(next) = NEXT.take()
        {
            *target = next;
            return Ok(());
        }
        nova_tls::provider().secure_random.fill(target)
    }
}

/// X25519 sempre con la stessa chiave: di segreto, nelle prove, non c'è nulla.
#[derive(Debug)]
struct Fixed;

struct Exchange(StaticSecret, PublicKey);

impl SupportedKxGroup for Fixed {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let secret = StaticSecret::from([9; 32]);
        let public = PublicKey::from(&secret);
        Ok(Box::new(Exchange(secret, public)))
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

impl ActiveKeyExchange for Exchange {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let peer = <[u8; 32]>::try_from(peer).map_err(|_| Error::DecryptError)?;
        let shared = self.0.diffie_hellman(&PublicKey::from(peer));
        Ok(SharedSecret::from(&shared.as_bytes()[..]))
    }

    fn pub_key(&self) -> &[u8] {
        self.1.as_bytes()
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

/// Le scelte di un server che nasconde i nomi. Solo cifrature con SHA-256, con cui si calcola la dimostrazione.
fn config(protocols: &[Vec<u8>]) -> ServerConfig {
    let mut provider: CryptoProvider = nova_tls::provider();
    provider
        .cipher_suites
        .retain(|suite| suite.suite() != CipherSuite::TLS13_AES_256_GCM_SHA384);
    provider.kx_groups = vec![&Fixed];
    provider.secure_random = &Chosen;
    #[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
    let mut config = ServerConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Certificates));
    config.alpn_protocols = protocols.to_vec();
    config
}

/// Le scelte dello stesso server per chi mostra il nome.
#[must_use]
pub fn visible_config() -> Arc<ServerConfig> {
    Arc::new(config(&[]))
}

/// Gli otto byte che dimostrano di aver letto il saluto nascosto: RFC 9849, cap. 7.2.
#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
fn prove(hello: &[u8], answer: &[u8]) -> [u8; PROOF] {
    let mut answer = answer.to_vec();
    answer[RANDOM.end - PROOF..RANDOM.end].fill(0);
    let transcript = Sha256::new_with_prefix(hello).chain_update(answer);
    let label = b"tls13 ech accept confirmation";
    let mut info = vec![0, PROOF as u8, label.len() as u8];
    info.extend(label);
    info.push(32);
    info.extend(&transcript.finalize()[..]);
    let mut proof = [0; PROOF];
    let key = Hkdf::<Sha256>::new(Some(&[0; 32]), &hello[RANDOM]);
    key.expand(&info, &mut proof).unwrap();
    proof
}

/// Risponde a un saluto. La connessione ha già la risposta da inviare.
#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
fn respond(config: &Arc<ServerConfig>, hello: &[u8], random: [u8; 32]) -> ServerConnection {
    let mut connection = ServerConnection::new(Arc::clone(config)).unwrap();
    let record = [&[HANDSHAKE, 3, 3], &*long(hello)].concat();
    NEXT.set(Some(random));
    connection.read_tls(&mut &*record).unwrap();
    // Un saluto che non va bene lascia un avviso da inviare.
    let _ = connection.process_new_packets();
    NEXT.set(None);
    connection
}

/// La connessione di chi ha nascosto il nome, a partire dal suo primo messaggio, con uno di questi protocolli. `None` se non
/// lo ha nascosto, o se ha usato una chiave dimenticata: allora il saluto da ascoltare è quello visibile.
///
/// # Panics
///
/// Il saluto nascosto non è valido.
#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
#[must_use]
pub fn accept(record: &[u8], protocols: &[Vec<u8>]) -> Option<ServerConnection> {
    let hello = open(record)?;
    let config = Arc::new(config(protocols));
    let mut random = [0; 32];
    let provider = nova_tls::provider();
    provider.secure_random.fill(&mut random).unwrap();
    let mut answer = Vec::new();
    let mut first = respond(&config, &hello, random);
    first.write_tls(&mut answer).unwrap();
    let mut reader = Reader(&answer[RECORD - 2..]);
    let answer = reader.long().unwrap();
    assert_eq!(answer[0], 2, "il server non ha accettato il saluto");
    random[32 - PROOF..].copy_from_slice(&prove(&hello, answer));
    Some(respond(&config, &hello, random))
}
