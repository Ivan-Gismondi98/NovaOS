//! Connessioni cifrate per i programmi: TLS 1.3 sopra qualsiasi canale di byte, di solito un `TcpStream`. TLS 1.2 è
//! ammesso solo con [`Client::for_sites`].
//!
//! Il protocollo è di `rustls` e i calcoli delle librerie RustCrypto e dalek, tutte in Rust: qui ci sono solo il
//! collegamento tra le due, in [`provider`], e le scelte di NOVA OS. **Non esiste un modo per accettare un
//! certificato non valido.**

#![forbid(unsafe_code)]

mod address;
mod cipher;
mod digest;
mod exchange;
mod hidden;
mod older;
pub mod revocation;
mod session;
mod signature;

pub use address::is_public;
pub use hidden::{HiddenName, Rejection, hiding_suites};
pub use session::{Refusal, Session};

use std::io::{self, Read, Write};
use std::sync::Arc;

use revocation::Certificate;
use rustls::client::Resumption;
use rustls::crypto::{CryptoProvider, GetRandomFailed, KeyProvider, SecureRandom};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::sign::SigningKey;
use rustls::version::{TLS12, TLS13};
use rustls::{
    ClientConfig, ClientConnection, ConfigBuilder, Error, RootCertStore, StreamOwned,
    SupportedProtocolVersion, WantsVerifier,
};

/// Autorità di cui un programma si fida, e scelte comuni alle sue connessioni. Copiarlo costa poco.
#[derive(Clone)]
pub struct Client {
    config: Arc<ClientConfig>,
    /// Le stesse autorità di `config`, da cui non si possono più leggere.
    roots: Arc<RootCertStore>,
}

fn add(roots: &mut RootCertStore, authorities: &[&[u8]]) -> io::Result<()> {
    for authority in authorities {
        let authority = CertificateDer::from(authority.to_vec());
        roots.add(authority).map_err(io::Error::other)?;
    }
    Ok(())
}

/// Le scelte comuni a tutte le connessioni.
fn finish(
    config: ConfigBuilder<ClientConfig, WantsVerifier>,
    roots: &Arc<RootCertStore>,
) -> Arc<ClientConfig> {
    let mut config = config
        .with_root_certificates(Arc::clone(roots))
        .with_no_client_auth();
    // Riprendere una connessione precedente è più veloce, ma permette al server di riconoscere chi torna.
    config.resumption = Resumption::disabled();
    Arc::new(config)
}

impl Client {
    /// Si fida delle autorità riconosciute da Mozilla. L'elenco fa parte del programma e si aggiorna con esso.
    ///
    /// # Errors
    ///
    /// Non accade con l'elenco e gli algoritmi inclusi.
    pub fn public() -> io::Result<Self> {
        Self::public_and(&[])
    }

    /// Come [`Self::public`], con in più le autorità di `others`, in formato DER.
    ///
    /// # Errors
    ///
    /// Un'autorità non è un certificato valido.
    pub fn public_and(others: &[&[u8]]) -> io::Result<Self> {
        let mut roots: RootCertStore = webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect();
        add(&mut roots, others)?;
        Self::with_store(roots, provider(), &[&TLS13])
    }

    /// Come [`Self::public`], per i siti che si visitano: accetta anche TLS 1.2, con i soli algoritmi ancora sicuri. Si
    /// fida anche delle autorità di `others`, in formato DER.
    ///
    /// # Errors
    ///
    /// Un'autorità non è un certificato valido.
    pub fn for_sites(others: &[&[u8]]) -> io::Result<Self> {
        let mut roots: RootCertStore = webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect();
        add(&mut roots, others)?;
        Self::with_store(roots, provider_for_sites(), &[&TLS13, &TLS12])
    }

    /// Si fida solo delle autorità indicate, ciascuna un certificato in formato DER.
    ///
    /// # Errors
    ///
    /// Un'autorità non è un certificato valido.
    pub fn trusting(authorities: &[&[u8]]) -> io::Result<Self> {
        let mut roots = RootCertStore::empty();
        add(&mut roots, authorities)?;
        Self::with_store(roots, provider(), &[&TLS13])
    }

    fn with_store(
        roots: RootCertStore,
        provider: CryptoProvider,
        versions: &[&'static SupportedProtocolVersion],
    ) -> io::Result<Self> {
        let roots = Arc::new(roots);
        let config = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(versions)
            .map_err(io::Error::other)?;
        Ok(Self {
            config: finish(config, &roots),
            roots,
        })
    }

    /// Protocolli che il programma sa usare dopo la cifratura, in ordine di preferenza, come `h2`.
    #[must_use]
    pub fn with_protocols(&self, protocols: &[&str]) -> Self {
        let mut config = ClientConfig::clone(&self.config);
        config.alpn_protocols = protocols
            .iter()
            .map(|name| name.as_bytes().to_vec())
            .collect();
        Self {
            config: Arc::new(config),
            roots: Arc::clone(&self.roots),
        }
    }

    /// Lo stesso programma, per una sola connessione che nasconde il nome del server a chi osserva la rete. Usa solo
    /// TLS 1.3. Se il server non riconosce le chiavi la connessione non si apre: vedere [`Rejection`].
    ///
    /// # Errors
    ///
    /// Non accade con gli algoritmi inclusi.
    pub fn hiding(&self, name: &HiddenName) -> io::Result<Self> {
        let provider = Arc::clone(self.config.crypto_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_ech(name.mode())
            .map_err(io::Error::other)?;
        let mut config = finish(config, &self.roots);
        if let Some(config) = Arc::get_mut(&mut config) {
            config
                .alpn_protocols
                .clone_from(&self.config.alpn_protocols);
        }
        Ok(Self {
            config,
            roots: Arc::clone(&self.roots),
        })
    }

    /// Rende cifrato `stream`, che deve essere collegato a `name`: un nome o un indirizzo. Al ritorno il server ha
    /// dimostrato di esserlo. L'attesa è quella impostata su `stream`.
    ///
    /// # Errors
    ///
    /// Il nome non è valido, la connessione si interrompe, oppure il certificato non è accettato: in questo caso
    /// l'errore è [`io::ErrorKind::InvalidData`] e nessun dato del programma è stato inviato.
    pub fn connect<S: Read + Write>(&self, name: &str, stream: S) -> io::Result<Stream<S>> {
        let name = ServerName::try_from(name.to_owned())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let connection = ClientConnection::new(Arc::clone(&self.config), name.clone())
            .map_err(io::Error::other)?;
        let mut stream = StreamOwned::new(connection, stream);
        while stream.conn.is_handshaking() {
            stream.conn.complete_io(&mut stream.sock)?;
        }
        Ok(Stream(stream, name))
    }
}

/// Connessione cifrata. Leggere restituisce zero solo se il server ha concluso: se si interrompe prima, l'errore è
/// [`io::ErrorKind::UnexpectedEof`], perché qualcuno potrebbe averla tagliata.
pub struct Stream<S: Read + Write>(StreamOwned<ClientConnection, S>, ServerName<'static>);

impl<S: Read + Write> Stream<S> {
    /// Il protocollo scelto dal server tra quelli di [`Client::with_protocols`].
    #[must_use]
    pub fn protocol(&self) -> Option<&str> {
        let protocol = self.0.conn.alpn_protocol()?;
        std::str::from_utf8(protocol).ok()
    }

    /// Ciò con cui il server si è fatto riconoscere, per sapere se è stato revocato.
    #[must_use]
    pub fn certificate(&self) -> Option<Certificate> {
        Certificate::new(self.0.conn.peer_certificates(), &self.1)
    }

    /// Avvisa il server che non arriverà altro. Il canale resta aperto, e le sue risposte si possono ancora leggere.
    ///
    /// # Errors
    ///
    /// La connessione si è interrotta.
    pub fn finish(&mut self) -> io::Result<()> {
        self.0.conn.send_close_notify();
        while self.0.conn.wants_write() {
            self.0.conn.write_tls(&mut self.0.sock)?;
        }
        self.0.sock.flush()
    }

    /// Riempie `target` con byte che derivano dalle chiavi della connessione, e che conosce solo il server: RFC 8446,
    /// cap. 7.5.
    ///
    /// # Errors
    ///
    /// `target` è troppo lungo.
    pub fn export(&self, label: &[u8], context: &[u8], target: &mut [u8]) -> io::Result<()> {
        let connection = &self.0.conn;
        let exported = connection.export_keying_material(target, label, Some(context));
        exported.map(drop).map_err(io::Error::other)
    }

    /// Il canale sottostante, per esempio per cambiare l'attesa. Non va letto né scritto.
    #[must_use]
    pub fn channel(&self) -> &S {
        &self.0.sock
    }
}

impl<S: Read + Write> Read for Stream<S> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        self.0.read(target)
    }
}

impl<S: Read + Write> Write for Stream<S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Gli algoritmi che `rustls` può usare: solo TLS 1.3.
#[must_use]
pub fn provider() -> CryptoProvider {
    CryptoProvider {
        cipher_suites: cipher::suites().to_vec(),
        kx_groups: vec![&exchange::X25519, &exchange::P256],
        signature_verification_algorithms: signature::ALGORITHMS,
        secure_random: &Processor,
        key_provider: &NoKeys,
    }
}

/// Come [`provider`], con in più quelli di TLS 1.2.
#[must_use]
pub fn provider_for_sites() -> CryptoProvider {
    let mut provider = provider();
    provider.cipher_suites.extend(older::suites());
    provider
}

/// Numeri casuali del sistema.
#[derive(Debug)]
struct Processor;

impl SecureRandom for Processor {
    fn fill(&self, target: &mut [u8]) -> Result<(), GetRandomFailed> {
        random(target)
    }
}

#[cfg(target_os = "nova")]
fn random(target: &mut [u8]) -> Result<(), GetRandomFailed> {
    nova_rt::random(target).map_err(|_| GetRandomFailed)
}

#[cfg(not(target_os = "nova"))]
fn random(target: &mut [u8]) -> Result<(), GetRandomFailed> {
    let source = std::fs::File::open("/dev/urandom");
    source
        .and_then(|mut source| source.read_exact(target))
        .map_err(|_| GetRandomFailed)
}

/// I programmi si collegano ai server, ma non si presentano con un proprio certificato.
#[derive(Debug)]
struct NoKeys;

impl KeyProvider for NoKeys {
    fn load_private_key(&self, _: PrivateKeyDer<'static>) -> Result<Arc<dyn SigningKey>, Error> {
        Err(Error::General("chiavi private non previste".into()))
    }
}
