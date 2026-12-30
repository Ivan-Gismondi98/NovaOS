//! Schede di rete, con il cavo e Wi-Fi. Quando ne manca una, o si ferma, si chiede di nuovo.

use core::time::Duration;

use nova_ethernet::{Address, Link as Cable, MAX_PACKET, SLOTS};
use nova_ethernet_port::{Interface, InterfaceError, Port};
use nova_net_stack::Link;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_service::{Manager, read_group};
use nova_wifi_client::{SERVICE, Wifi};

/// Attesa prima di chiedere di nuovo una scheda. Raddoppia ogni volta, fino al massimo.
const FIRST_RETRY: Duration = Duration::from_millis(200);
const LAST_RETRY: Duration = Duration::from_secs(20);
/// Indirizzo usato finché non c'è mai stata una scheda: nessun pacchetto esce dal computer. Il secondo bit indica che
/// non appartiene a un produttore.
const NO_CARD: Address = Address([2, 0, 0, 0, 0, 1]);

/// Scheda pronta.
struct Used {
    /// Verso il driver, o verso il servizio Wi-Fi: si chiude quando si ferma.
    source: Source,
    /// Ultimo stato visto del collegamento.
    link: Cable,
    port: Port,
    address: Address,
}

enum Source {
    Driver(Channel),
    Wifi(Wifi),
}

impl Source {
    fn channel(&self) -> &Channel {
        match self {
            Self::Driver(channel) => channel,
            Self::Wifi(wifi) => &wifi.0,
        }
    }
}

impl Used {
    fn open(driver: Channel) -> Result<Self, InterfaceError> {
        let interface = Interface::new(driver);
        let address = interface.describe()?.address;
        if !address.is_unicast() {
            return Err(InterfaceError::Refused);
        }
        Ok(Self {
            port: open_port(&interface)?,
            link: Cable::default(),
            source: Source::Driver(interface.into_channel()),
            address,
        })
    }

    fn open_wifi(wifi: Wifi) -> Option<Self> {
        let (address, handles) = wifi.open_card().ok()?;
        let address = Address(address);
        Some(Self {
            port: Port::join(handles).filter(|_| address.is_unicast())?,
            link: Cable::default(),
            source: Source::Wifi(wifi),
            address,
        })
    }

    /// Il servizio Wi-Fi si presenta a ogni rete con un altro indirizzo: a ogni nuovo collegamento lo si chiede. `None` se
    /// non risponde.
    fn follow(&mut self) -> Option<()> {
        let link = self.port.link();
        if let Source::Wifi(wifi) = &self.source
            && link != self.link
            && link.is_connected
        {
            self.address = Address(wifi.address().ok()?);
        }
        self.link = link;
        self.address.is_unicast().then_some(())
    }

    fn is_connected(&self) -> bool {
        self.port.link().is_connected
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

/// Quando chiedere una scheda che manca, e l'attesa successiva.
#[derive(Clone, Copy)]
struct Retry(Duration, Duration);

impl Retry {
    fn start() -> Self {
        Self(nova_rt::now(), FIRST_RETRY)
    }

    /// Vero se è il momento, e allora prepara la volta successiva.
    fn take(&mut self, now: Duration) -> bool {
        let is_due = now >= self.0;
        if is_due {
            *self = Self(now + self.1, (self.1 * 2).min(LAST_RETRY));
        }
        is_due
    }
}

/// Che cosa è cambiato con la scheda scelta.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Card,
    /// Anche l'indirizzo, passando per il Wi-Fi: chi ascolta non deve riconoscere il computer di prima.
    Identity,
}

/// Posizioni in [`Card::used`].
const CABLE: usize = 0;
const WIFI: usize = 1;

/// Una scheda con il cavo e una Wi-Fi, usate una alla volta: il cavo, quando è collegato, ha la precedenza.
///
/// I protocolli non prevedono errori: dopo il primo la scheda si lascia, e i pacchetti si perdono come con un cavo
/// scollegato.
pub(crate) struct Card {
    used: [Option<Used>; 2],
    current: usize,
    /// Della scheda in uso, o dell'ultima.
    address: Address,
    /// Il computer ha una scheda con il cavo, anche se il suo driver non è ancora pronto o si è fermato.
    exists: bool,
    retry: Retry,
    /// Manca se non c'è un servizio Wi-Fi.
    wifi_retry: Option<Retry>,
}

impl Card {
    pub(crate) fn new(group: Option<Handle>, manager: &mut Manager) -> Result<Self, CallError> {
        let mut card = Self {
            used: [None, None],
            current: CABLE,
            address: NO_CARD,
            exists: false,
            retry: Retry::start(),
            wifi_retry: Some(Retry::start()),
        };
        if let Some(group) = group {
            card.give(group);
        }
        card.find_wifi(manager)?;
        card.choose();
        Ok(card)
    }

    /// Usa la prima scheda funzionante di questo gruppo, se ne manca una. Poi va chiamato [`Self::choose`].
    pub(crate) fn give(&mut self, group: Handle) {
        let used = &mut self.used[CABLE];
        let count = read_group(group, |driver| {
            if used.is_none() {
                *used = Used::open(driver).ok();
            }
        });
        self.exists = count > 0;
    }

    /// Chiede la scheda al servizio Wi-Fi, se manca ed è il momento. Poi va chiamato [`Self::choose`].
    pub(crate) fn find_wifi(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        if let Some(retry) = &mut self.wifi_retry
            && self.used[WIFI].is_none()
            && retry.take(nova_rt::now())
        {
            match manager.connect(SERVICE)? {
                Some(channel) => self.used[WIFI] = Used::open_wifi(Wifi(channel)),
                None => self.wifi_retry = None,
            }
        }
        Ok(())
    }

    /// Passa alla scheda collegata a una rete.
    pub(crate) fn choose(&mut self) -> Option<Change> {
        let is_connected = |used: &Option<Used>| used.as_ref().is_some_and(Used::is_connected);
        let best = self
            .used
            .iter()
            .position(is_connected)
            .or_else(|| self.used[self.current].is_some().then_some(self.current))
            .or_else(|| self.used.iter().position(Option::is_some));
        let best = best?;
        let used = self.used[best].as_ref()?;
        let is_other = used.address != self.address;
        let change = if is_other && [best, self.current].contains(&WIFI) {
            Some(Change::Identity)
        } else {
            (is_other || best != self.current).then_some(Change::Card)
        };
        self.current = best;
        self.address = used.address;
        change
    }

    pub(crate) fn address(&self) -> Address {
        self.address
    }

    /// Stato del cavo, o della rete Wi-Fi. `None` senza una scheda.
    pub(crate) fn cable(&self) -> Option<Cable> {
        self.used[self.current]
            .as_ref()
            .map(|used| used.port.link())
    }

    /// Oggetti da attendere: i canali verso i driver e i loro avvisi.
    pub(crate) fn objects(&self) -> impl Iterator<Item = &Handle> {
        let used = self.used.iter().flatten();
        used.flat_map(|used| [&used.source.channel().0, used.port.event()])
    }

    /// Lascia le schede il cui driver si è fermato: non invia messaggi di sua iniziativa, ma il canale si chiude. Da
    /// quella non in uso toglie i pacchetti arrivati, che non servono a nessuno.
    pub(crate) fn check(&mut self) {
        for index in 0..self.used.len() {
            let is_current = index == self.current;
            self.try_use(index, |used| {
                used.follow()?;
                let received = used.source.channel().receive(&mut [], Some(Duration::ZERO));
                if !is_current {
                    let mut packet = [0; MAX_PACKET];
                    for _ in 0..SLOTS {
                        if used.port.receive(&mut packet).ok()?.is_none() {
                            break;
                        }
                    }
                    used.port.notify().ok()?;
                }
                (received.err() == Some(CallError::TimedOut)).then_some(())
            });
        }
    }

    /// Avvisa il driver, se ci sono novità.
    pub(crate) fn notify(&mut self) {
        self.try_use(self.current, |used| used.port.notify().ok());
    }

    /// Con `None` la scheda non è più utilizzabile, e si lascia.
    fn try_use<T>(
        &mut self,
        index: usize,
        action: impl FnOnce(&mut Used) -> Option<T>,
    ) -> Option<T> {
        let result = action(self.used[index].as_mut()?);
        if result.is_none() {
            self.used[index] = None;
            if index == CABLE {
                self.retry = Retry::start();
            } else {
                self.wifi_retry = Some(Retry::start());
            }
        }
        result
    }

    /// Attesa prima della prossima richiesta.
    pub(crate) fn next_request(&self, now: Duration) -> Option<Duration> {
        let is_missing = self.exists && self.used[CABLE].is_none();
        let cable = is_missing.then_some(self.retry);
        let wifi = self.wifi_retry.filter(|_| self.used[WIFI].is_none());
        let next = cable.into_iter().chain(wifi).map(|retry| retry.0).min()?;
        Some(next.saturating_sub(now))
    }

    /// Vero se è il momento di chiedere una scheda con il cavo.
    pub(crate) fn take_request(&mut self, now: Duration) -> bool {
        self.exists && self.used[CABLE].is_none() && self.retry.take(now)
    }
}

impl Link for Card {
    fn has_room(&self) -> bool {
        // Senza scheda i pacchetti si perdono, ma quelli diretti a questo computer devono passare.
        let used = self.used[self.current].as_ref();
        used.is_none_or(|used| used.port.has_room().unwrap_or(true))
    }

    fn send(&mut self, packet: &[u8]) {
        self.try_use(self.current, |used| used.port.send(packet).ok());
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        self.try_use(self.current, |used| used.port.receive(target).ok())?
    }
}
