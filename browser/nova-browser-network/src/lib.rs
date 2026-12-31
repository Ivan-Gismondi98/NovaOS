//! Rete di NOVA Browser. Il motore, che non ne ha una, chiede qui le connessioni con i siti.
//!
//! Tutto avviene in un solo thread, che non attende mai una connessione alla volta: sceglie quali aprire, cerca gli
//! indirizzi, cifra, controlla i certificati e consegna i dati. **Il motore riceve soltanto ciò che arriva da un server che
//! ha dimostrato di essere quello chiesto**, e non può raggiungere la rete di casa. Ciò che chiede può essere scritto da
//! chi attacca: una richiesta sbagliata si rifiuta, senza interrompere le altre.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")
)]

mod checks;
mod connection;
mod keys;
mod links;
#[cfg(target_os = "linux")]
mod local;
#[cfg(target_os = "nova")]
mod system;
#[cfg(test)]
mod tests;

use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;
use std::time::Duration;

use nova_engine_client::{Replies, Request};
use nova_tls::Client;

#[cfg(target_os = "linux")]
pub use local::Local;
pub use nova_tls::Refusal;
pub use nova_tls::is_public;
#[cfg(target_os = "nova")]
pub use system::Internet;

/// Richieste che attendono il thread della rete. Oltre, attende chi legge i messaggi del motore.
const MAX_ORDERS: usize = 64;

/// Perché una connessione non c'è.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Al browser non è permesso usare la rete.
    Forbidden,
    /// Il computer non è collegato.
    Offline,
    /// Il servizio di rete si è fermato: solo un altro avvio del browser lo ritrova.
    Stopped,
    /// Il nome non esiste.
    Unknown,
    /// Nessuno risponde, o non in tempo.
    Silent,
    /// Il server c'è, e non accetta la connessione.
    Closed,
    /// È un dispositivo della rete di casa, o questo computer.
    Local,
    /// La cifratura non dimostra che il server è quello chiesto.
    Unsafe(Refusal),
}

/// Con chi il motore voleva collegarsi, con il nome in minuscolo.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Server {
    pub host: String,
    pub port: u16,
}

/// Ciò che la finestra deve sapere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// Il server ha dimostrato di essere quello chiesto, e ciò che passa è cifrato.
    Verified(Server),
    Failed(Server, Reason),
}

/// La rete del sistema. Nulla attende, tranne [`System::wait`].
pub trait System: Send + 'static {
    type Lookup;
    type Channel: Read + Write;

    /// Prima di cominciare: sveglia [`System::wait`] da un altro thread.
    fn waker(&self) -> Box<dyn Fn() + Send>;
    /// La rete si può usare: il cavo è collegato, e il permesso c'è.
    fn check(&self) -> Result<(), Reason>;
    /// Inizia a cercare gli indirizzi di un nome.
    fn resolve(&mut self, host: &str) -> Result<Self::Lookup, Reason>;
    /// Gli indirizzi, appena ci sono.
    fn addresses(&mut self, lookup: &mut Self::Lookup) -> Option<Result<Vec<IpAddr>, Reason>>;
    /// Inizia a cercare le chiavi con cui un sito fa nascondere il proprio nome.
    fn find_keys(&mut self, host: &str) -> Result<Self::Lookup, Reason>;
    /// Le chiavi, appena ci sono. Nessun byte se il sito non ne pubblica, o se il nome è già passato in chiaro.
    fn keys(&mut self, lookup: &mut Self::Lookup) -> Option<Result<Vec<u8>, Reason>>;
    /// Inizia una connessione.
    fn connect(&mut self, address: SocketAddr) -> Result<Self::Channel, Reason>;
    /// Vero quando l'altra parte ha risposto.
    fn is_open(&mut self, channel: &mut Self::Channel) -> Result<bool, Reason>;
    /// Non si invierà altro.
    fn finish(&mut self, channel: &mut Self::Channel);
    /// Attende una novità su uno di questi, oppure [`System::waker`], per non più di `timeout`.
    fn wait(
        &mut self,
        lookups: &[&Self::Lookup],
        channels: &[&Self::Channel],
        timeout: Option<Duration>,
    );
}

/// Interrompe ogni connessione chiesta finora, da un altro thread. Le successive si aprono come sempre, anche se il thread
/// della rete era occupato e se ne accorge più tardi.
pub struct Stopper {
    /// La prima connessione da non interrompere, 0 se non c'è nulla da fare.
    until: Arc<AtomicU64>,
    next: Arc<AtomicU64>,
    waker: Box<dyn Fn() + Send>,
}

impl Stopper {
    pub fn stop(&self) {
        self.until
            .store(self.next.load(Ordering::Acquire), Ordering::Release);
        (self.waker)();
    }
}

/// Avvia il thread della rete. Restituisce chi gli consegna le richieste del motore, e chi le interrompe. Il thread finisce
/// con il primo. `report` viene chiamata da quel thread, sempre prima che il motore riceva la risposta corrispondente.
///
/// `authorities` sono altre autorità di cui fidarsi, oltre a quelle riconosciute da Mozilla: solo per le prove.
///
/// # Errors
///
/// Un'autorità non è valida, o manca la memoria per il thread.
pub fn start<S: System>(
    system: S,
    authorities: &[&[u8]],
    replies: Replies,
    report: impl FnMut(Report) + Send + 'static,
) -> io::Result<(impl FnMut(u32, Request) + Send + 'static, Stopper)> {
    let client = Client::for_sites(authorities)?;
    let stopper = Stopper {
        until: Arc::default(),
        next: Arc::default(),
        waker: system.waker(),
    };
    let until = Arc::clone(&stopper.until);
    let (sender, waiting) = sync_channel(MAX_ORDERS);
    let mut orders = Orders {
        sender: Some(sender),
        next: Arc::clone(&stopper.next),
        waker: system.waker(),
    };
    thread::Builder::new().spawn(move || {
        links::Links::new(system, &client, replies, report).run(&waiting, &until);
    })?;
    let handle = move |connection, request| orders.send(connection, request);
    Ok((handle, stopper))
}

struct Orders {
    sender: Option<SyncSender<(u32, Request)>>,
    next: Arc<AtomicU64>,
    waker: Box<dyn Fn() + Send>,
}

impl Orders {
    fn send(&mut self, connection: u32, request: Request) {
        if let Some(sender) = &self.sender {
            if matches!(request, Request::Connect { .. }) {
                self.next
                    .store(u64::from(connection) + 1, Ordering::Release);
            }
            // Se il thread è finito, è finito anche il motore.
            let _ = sender.send((connection, request));
            (self.waker)();
        }
    }
}

impl Drop for Orders {
    fn drop(&mut self) {
        // Prima si chiude, poi si avvisa: il thread trova la fine.
        self.sender = None;
        (self.waker)();
    }
}
