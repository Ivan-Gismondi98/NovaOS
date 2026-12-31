//! Server TLS che rimanda indietro ciò che riceve. Il nome chiesto dal client decide quale errore commette.
//!
//! Certificati e chiave sono in `certificates`, creati da `generate.sh`: servono solo alle prove.

use std::io::{ErrorKind, Read, Write};
use std::sync::Arc;

use p256::ecdsa::signature::Signer as _;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::CertificateDer;
use rustls::server::{ClientHello, ResolvesServerCert, ServerConnection};
use rustls::sign::{CertifiedKey, Signer, SigningKey};
use rustls::version::{TLS12, TLS13};
use rustls::{Error, ServerConfig, SignatureAlgorithm, SignatureScheme, SupportedProtocolVersion};

/// L'autorità di cui si fida chi prova.
pub const AUTHORITY: &[u8] = include_bytes!("../certificates/radice.der");
/// Nome per cui tutto è corretto. Il certificato vale anche per l'indirizzo 10.0.2.2.
pub const VALID: &str = "tls.prova";
/// Nomi il cui certificato non va accettato, nell'ordine: scaduto; di un'autorità sconosciuta; valido per altri nomi;
/// garantito da una chiave troppo corta; garantito da chi non può garantire per altri; con una firma alterata; corretto, ma chi
/// lo presenta non ha la sua chiave.
pub const REFUSED: [&str; 7] = [
    "scaduto.prova",
    "ignoto.prova",
    "altro.prova",
    "debole.prova",
    "abusivo.prova",
    "manomesso.prova",
    "falso.prova",
];
/// Nome per cui la risposta arriva alterata.
pub const ALTERED: &str = "alterato.prova";
/// Nome per cui la connessione si chiude dopo la risposta senza dire che è conclusa.
pub const CUT: &str = "tagliato.prova";
/// Protocollo accettato dopo la cifratura.
pub const PROTOCOL: &str = "eco";

/// Certificati presentati per [`VALID`]: il proprio e quello dell'autorità intermedia.
pub const INTERMEDIATE: &[u8] = include_bytes!("../certificates/intermedia.der");
pub const CERTIFICATE: &[u8] = include_bytes!("../certificates/valido.der");
const KEY: &[u8; 32] = include_bytes!("../certificates/server.key");

/// Scelte comuni a tutte le connessioni.
#[derive(Clone)]
pub struct Server(Arc<ServerConfig>);

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Server {
    /// `provider` indica gli algoritmi che il server accetta.
    #[must_use]
    pub fn new(provider: CryptoProvider) -> Self {
        Self::with_version(provider, &TLS13)
    }

    /// Come [`Self::new`], ma conosce solo TLS 1.2.
    #[must_use]
    pub fn older(provider: CryptoProvider) -> Self {
        Self::with_version(provider, &TLS12)
    }

    fn with_version(provider: CryptoProvider, version: &'static SupportedProtocolVersion) -> Self {
        let mut config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[version])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Certificates));
        config.alpn_protocols = vec![
            PROTOCOL.into(),
            crate::time::PROTOCOL.into(),
            crate::names::PROTOCOL.into(),
        ];
        Self(Arc::new(config))
    }

    #[must_use]
    pub fn accept(&self) -> Session {
        Session {
            connection: ServerConnection::new(Arc::clone(&self.0)).unwrap(),
            has_ended: false,
        }
    }
}

/// Una connessione, senza il canale che la trasporta.
pub struct Session {
    connection: ServerConnection,
    has_ended: bool,
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Session {
    /// Riceve byte dal client e restituisce quelli da inviargli.
    pub fn receive(&mut self, data: &[u8]) -> Vec<u8> {
        self.respond(data, <[u8]>::to_vec)
    }

    /// Come [`Self::receive`], ma a ogni parte di testo risponde con `reply` invece di rimandarla indietro.
    pub fn respond(&mut self, data: &[u8], mut reply: impl FnMut(&[u8]) -> Vec<u8>) -> Vec<u8> {
        self.respond_knowing(data, |_, text| reply(text))
    }

    /// Come [`Self::respond`], con ciò che si sa della connessione.
    pub fn respond_knowing(
        &mut self,
        mut data: &[u8],
        mut reply: impl FnMut(&ServerConnection, &[u8]) -> Vec<u8>,
    ) -> Vec<u8> {
        let mut answer = Vec::new();
        while !data.is_empty() && !self.has_ended {
            self.connection.read_tls(&mut data).unwrap();
            let state = self.connection.process_new_packets();
            // Il client può interrompere l'accordo con un avviso.
            self.has_ended |= state.is_err();
            let mut text = Vec::new();
            let is_concluded = match self.connection.reader().read_to_end(&mut text) {
                Ok(_) => true,
                Err(error) => {
                    assert_eq!(error.kind(), ErrorKind::WouldBlock);
                    false
                }
            };
            if !text.is_empty() {
                let reply = reply(&self.connection, &text);
                self.connection.writer().write_all(&reply).unwrap();
            }
            let name = self.connection.server_name().map(str::to_owned);
            let is = |other: &str| !text.is_empty() && name.as_deref() == Some(other);
            if is_concluded {
                self.connection.send_close_notify();
            }
            while self.connection.wants_write() {
                self.connection.write_tls(&mut answer).unwrap();
            }
            if is(ALTERED) {
                *answer.last_mut().unwrap() ^= 1;
            }
            self.has_ended |= is_concluded || is(CUT);
        }
        answer
    }

    /// Dopo aver inviato l'ultima risposta il canale va chiuso.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.has_ended
    }
}

#[derive(Debug)]
pub(crate) struct Certificates;

impl ResolvesServerCert for Certificates {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let mut key = *KEY;
        let mut own = CERTIFICATE.to_vec();
        let mut others: Vec<&[u8]> = vec![INTERMEDIATE];
        match hello.server_name() {
            Some("scaduto.prova") => own = include_bytes!("../certificates/scaduto.der").into(),
            Some("debole.prova") => {
                own = include_bytes!("../certificates/debole.der").into();
                others = vec![include_bytes!("../certificates/corta.der")];
            }
            Some("ignoto.prova") => {
                own = include_bytes!("../certificates/ignoto.der").into();
                others = vec![include_bytes!("../certificates/sconosciuta.der")];
            }
            Some("abusivo.prova") => {
                own = include_bytes!("../certificates/abusivo.der").into();
                others.insert(0, CERTIFICATE);
            }
            Some(crate::sites::REVOKED) => {
                own = include_bytes!("../certificates/revocato.der").into();
            }
            Some(crate::sites::CHECKED) => {
                own = include_bytes!("../certificates/garantito.der").into();
            }
            Some(crate::sites::UNCERTAIN) => {
                own = include_bytes!("../certificates/muto.der").into();
            }
            Some("manomesso.prova") => *own.last_mut()? ^= 1,
            Some("falso.prova") => key[31] ^= 1,
            Some(name) if crate::sites::NAMES.contains(&name) => {
                own = include_bytes!("../certificates/siti.der").into();
            }
            _ => {}
        }
        let chain = std::iter::once(own)
            .chain(others.into_iter().map(<[u8]>::to_vec))
            .map(CertificateDer::from);
        let key = p256::ecdsa::SigningKey::from_slice(&key).ok()?;
        Some(Arc::new(CertifiedKey::new(
            chain.collect(),
            Arc::new(ServerKey(key)),
        )))
    }
}

#[derive(Debug, Clone)]
struct ServerKey(p256::ecdsa::SigningKey);

const SCHEME: SignatureScheme = SignatureScheme::ECDSA_NISTP256_SHA256;

impl SigningKey for ServerKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        offered
            .contains(&SCHEME)
            .then(|| Box::new(self.clone()) as Box<dyn Signer>)
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        SignatureAlgorithm::ECDSA
    }
}

impl Signer for ServerKey {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, Error> {
        let signature: p256::ecdsa::Signature = self.0.sign(message);
        Ok(signature.to_der().as_bytes().to_vec())
    }

    fn scheme(&self) -> SignatureScheme {
        SCHEME
    }
}
