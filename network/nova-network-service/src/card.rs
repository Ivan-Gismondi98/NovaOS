//! Scheda di rete in uso. Quando manca, o si ferma, se ne chiede un'altra.

use core::time::Duration;

use nova_ethernet::{Address, Link as Cable, MAX_PACKET};
use nova_ethernet_port::{Interface, InterfaceError, Port};
use nova_net_stack::Link;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_service::read_group;

/// Attesa prima di chiedere di nuovo una scheda. Raddoppia ogni volta, fino al massimo.
const FIRST_RETRY: Duration = Duration::from_millis(200);
const LAST_RETRY: Duration = Duration::from_secs(20);
/// Indirizzo usato finché non c'è mai stata una scheda: nessun pacchetto esce dal computer. Il secondo bit indica che
/// non appartiene a un produttore.
const NO_CARD: Address = Address([2, 0, 0, 0, 0, 1]);

struct Used {
    interface: Interface,
    port: Port,
}

impl Used {
    fn open(driver: Channel) -> Result<(Self, Address), InterfaceError> {
        let interface = Interface::new(driver);
        let address = interface.describe()?.address;
        if !address.is_unicast() {
            return Err(InterfaceError::Refused);
        }
        let port = open_port(&interface)?;
        Ok((Self { interface, port }, address))
    }
}

/// Il driver può non aver ancora notato la fine del servizio precedente.
fn open_port(interface: &Interface) -> Result<Port, InterfaceError> {
    let end = nova_rt::now() + Duration::from_secs(1);
    loop {
        match interface.open() {
            Err(InterfaceError::Busy) if nova_rt::now() < end => {
                let _ = nova_rt::sleep(Duration::from_millis(5));
            }
            port => return port,
        }
    }
}

/// I protocolli non prevedono errori: dopo il primo la scheda si lascia, e i pacchetti si perdono come con un cavo
/// scollegato.
pub(crate) struct Card {
    used: Option<Used>,
    /// Della scheda in uso, o dell'ultima.
    address: Address,
    /// Il computer ha una scheda, anche se il suo driver non è ancora pronto o si è fermato.
    exists: bool,
    /// Quando chiederla e l'attesa successiva, se manca.
    retry: (Duration, Duration),
}

impl Card {
    pub(crate) fn new(group: Option<Handle>) -> Self {
        let mut card = Self {
            used: None,
            address: NO_CARD,
            exists: false,
            retry: (nova_rt::now(), FIRST_RETRY),
        };
        if let Some(group) = group {
            card.give(group);
        }
        card
    }

    /// Usa la prima scheda funzionante di questo gruppo, se ne manca una. Falso se non cambia nulla.
    pub(crate) fn give(&mut self, group: Handle) -> bool {
        let mut has_changed = false;
        let count = read_group(group, |driver| {
            if self.used.is_none()
                && let Ok((used, address)) = Used::open(driver)
            {
                self.used = Some(used);
                self.address = address;
                has_changed = true;
            }
        });
        self.exists = count > 0;
        has_changed
    }

    pub(crate) fn address(&self) -> Address {
        self.address
    }

    /// Stato del cavo. `None` senza una scheda.
    pub(crate) fn cable(&self) -> Option<Cable> {
        self.used.as_ref().map(|used| used.port.link())
    }

    /// Oggetti da attendere: il canale verso il driver e i suoi avvisi.
    pub(crate) fn objects(&self) -> [Option<&Handle>; 2] {
        let used = self.used.as_ref();
        [
            used.map(|used| &used.interface.channel().0),
            used.map(|used| used.port.event()),
        ]
    }

    /// Lascia la scheda se il suo driver si è fermato: non invia messaggi di sua iniziativa, ma il canale si chiude.
    pub(crate) fn check(&mut self) {
        self.try_use(|used| {
            let received = used
                .interface
                .channel()
                .receive(&mut [], Some(Duration::ZERO));
            (received.err() == Some(CallError::TimedOut)).then_some(())
        });
    }

    /// Avvisa il driver, se ci sono novità.
    pub(crate) fn notify(&mut self) {
        self.try_use(|used| used.port.notify().ok());
    }

    /// Con `None` la scheda non è più utilizzabile, e si lascia.
    fn try_use<T>(&mut self, action: impl FnOnce(&mut Used) -> Option<T>) -> Option<T> {
        let result = action(self.used.as_mut()?);
        if result.is_none() {
            self.used = None;
            self.retry = (nova_rt::now(), FIRST_RETRY);
        }
        result
    }

    /// Attesa prima della prossima richiesta.
    pub(crate) fn next_request(&self, now: Duration) -> Option<Duration> {
        let is_missing = self.exists && self.used.is_none();
        is_missing.then(|| self.retry.0.saturating_sub(now))
    }

    /// Vero se è il momento di chiedere una scheda.
    pub(crate) fn take_request(&mut self, now: Duration) -> bool {
        let (at, delay) = self.retry;
        let is_due = self.exists && self.used.is_none() && now >= at;
        if is_due {
            self.retry = (now + delay, (delay * 2).min(LAST_RETRY));
        }
        is_due
    }
}

impl Link for Card {
    fn has_room(&self) -> bool {
        // Senza scheda i pacchetti si perdono, ma quelli diretti a questo computer devono passare.
        let used = self.used.as_ref();
        used.is_none_or(|used| used.port.has_room().unwrap_or(true))
    }

    fn send(&mut self, packet: &[u8]) {
        self.try_use(|used| used.port.send(packet).ok());
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        self.try_use(|used| used.port.receive(target).ok())?
    }
}
