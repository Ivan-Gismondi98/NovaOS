//! Alloggiamenti in cui si collegano e si tolgono dispositivi a computer acceso.
//!
//! Un thread attende gli avvisi dei collegamenti. Un dispositivo nuovo riceve gli indirizzi, entra nell'elenco e viene
//! consegnato al programma iniziale. Per toglierne uno il thread chiede a chi lo usa di lasciarlo, poi spegne
//! l'alloggiamento. Finché qualcuno ne vede ancora i registri, al suo posto non compare niente altro: un dispositivo
//! nuovo riceve gli stessi indirizzi.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use core::time::Duration;

use nova_hal::Lock;
use nova_pci::{
    Address, Function, Kind, Power, SavedConfiguration, Slot, Status, Windows, command,
};
use nova_scheduler::{Affinity, Class};

use super::suspend::{NOTIFIERS, Notifier};
use super::{DEVICES, Device, Occupied, pause, reserve_interrupt, with_configuration};
use crate::channel::{Endpoint, SendError};
use crate::object::{Account, Event};
use crate::{isolation, system, threads, time};

/// Tempo concesso a un alloggiamento per eseguire un comando.
const COMMAND_TIME: Duration = Duration::from_secs(1);
/// Tempo concesso a un dispositivo appena acceso per rispondere.
const START_TIME: Duration = Duration::from_secs(1);
/// Attesa minima dopo l'accensione, stabilita dallo standard, e dopo un contatto incerto.
const SETTLE: Duration = Duration::from_millis(100);
/// Tempo concesso a chi usa il dispositivo per lasciarlo, prima di spegnerlo comunque.
const LEAVE_TIME: Duration = Duration::from_secs(10);
/// Attesa tra due controlli di ciò che non produce avvisi.
const POLL: Duration = Duration::from_millis(50);

/// Alloggiamento e dispositivi che contiene.
struct Bay {
    slot: Slot,
    windows: Windows,
    state: State,
}

enum State {
    Empty,
    Occupied(Vec<Arc<Device>>),
    /// Da liberare appena nessuno usa più i dispositivi.
    Leaving {
        devices: Vec<Arc<Device>>,
        /// Quando spegnerlo comunque. Assente se è già spento o vuoto.
        limit: Option<Duration>,
    },
}

/// Perché un dispositivo non è utilizzabile.
#[derive(Debug)]
enum Refusal {
    Silent,
    /// Contiene altri collegamenti tra bus, che il firmware dovrebbe aver previsto.
    HasBridges,
    /// Non accetta messaggi lunghi quanto quelli del collegamento.
    Messages,
    /// Non c'è posto per i suoi registri.
    NoRoom,
    /// Nessuna unità ne controllerebbe gli accessi alla memoria.
    NotIsolated,
}

/// Programma iniziale a cui consegnare i dispositivi, ed evento che sveglia il thread.
struct Reports {
    client: Option<Arc<Endpoint>>,
    news: Arc<Event>,
}

static REPORTS: Lock<Option<Reports>> = Lock::new(None);

/// Cerca gli alloggiamenti e avvia il thread che li segue, se ce ne sono.
pub(crate) fn init() {
    let bridges: Vec<_> = {
        let devices = DEVICES.lock();
        let list = devices.iter().flat_map(|devices| &devices.list);
        list.filter(|device| device.function.kind != Kind::Device)
            .map(Arc::clone)
            .collect()
    };
    let Some(charge) = Account::new().charge() else {
        return;
    };
    let news = Event::new(charge);
    let bays: Vec<_> = bridges
        .iter()
        .filter_map(|bridge| Bay::new(bridge, &news))
        .collect();
    if bays.is_empty() {
        return;
    }
    println!("Alloggiamenti per dispositivi: {}", bays.len());
    *REPORTS.lock() = Some(Reports {
        client: None,
        news: Arc::clone(&news),
    });
    let result = threads::spawn(Class::Interactive, Affinity::ANY, move || {
        follow(bays, &news);
    });
    if let Err(error) = result {
        println!("Alloggiamenti non seguiti: {error:?}");
    }
}

/// Vero se possono arrivare altri dispositivi.
pub(crate) fn exist() -> bool {
    REPORTS.lock().is_some()
}

/// Da ora consegna i dispositivi nuovi a chi ha l'altro capo di `client`.
pub(crate) fn report_to(client: Arc<Endpoint>) {
    if let Some(reports) = REPORTS.lock().as_mut() {
        reports.client = Some(client);
        reports.news.signal();
    }
}

/// Fa controllare di nuovo gli alloggiamenti.
pub(super) fn wake() {
    if let Some(reports) = REPORTS.lock().as_ref() {
        reports.news.signal();
    }
}

/// Il programma iniziale è finito.
pub(crate) fn stop_reports() {
    let mut reports = REPORTS.lock();
    let client = reports.as_mut().and_then(|reports| reports.client.take());
    drop(reports);
    // Fuori dal blocco: chiudere un canale sveglia chi lo attende.
    drop(client);
}

fn follow(mut bays: Vec<Bay>, news: &Event) {
    for bay in &mut bays {
        bay.check(true);
    }
    loop {
        let is_done = deliver();
        let is_leaving = |bay: &Bay| matches!(bay.state, State::Leaving { .. });
        let must_poll = !is_done || bays.iter().any(is_leaving);
        news.wait(must_poll.then_some(POLL));
        for bay in &mut bays {
            bay.check(false);
        }
    }
}

/// Consegna i dispositivi che il programma iniziale non conosce. Falso se la sua coda è piena.
fn deliver() -> bool {
    let client = match &*REPORTS.lock() {
        Some(Reports {
            client: Some(client),
            ..
        }) => Arc::clone(client),
        _ => return true,
    };
    for device in super::all() {
        if device.announced.load(Ordering::Relaxed) || device.is_leaving() {
            continue;
        }
        match system::offer(&client, &device) {
            Ok(()) => device.announced.store(true, Ordering::Relaxed),
            Err(SendError::Full) => return false,
            // Il programma iniziale è finito, e il sistema con lui.
            Err(_) => return true,
        }
    }
    true
}

impl Bay {
    /// `None` se oltre il collegamento non c'è un alloggiamento, o se non può avvisare.
    fn new(bridge: &Arc<Device>, news: &Arc<Event>) -> Option<Self> {
        let function = &bridge.function;
        let slot = with_configuration(|configuration| Slot::read(configuration, function))?;
        let devices = DEVICES.lock();
        let present = devices.iter().flat_map(|devices| &devices.list);
        let present: Vec<_> = present
            .filter(|device| device.function.address.bus == slot.bus)
            .map(Arc::clone)
            .collect();
        drop(devices);
        let status = with_configuration(|configuration| slot.take_status(configuration));
        if !present.is_empty() && !status.is_present {
            // Se ne occupa il firmware, e l'alloggiamento non sa che cosa contiene: seguirlo toglierebbe un
            // dispositivo che funziona.
            println!("Alloggiamento {} lasciato al firmware", slot.bridge);
            return None;
        }
        let interrupts = function.interrupts?;
        let entry = if interrupts.count() > slot.interrupt {
            slot.interrupt
        } else {
            0
        };
        // Il firmware può aver lasciato spento un collegamento che non porta a niente.
        bridge.change_command(0, command::MEMORY | command::BUS_MASTER);
        let connected = bridge.prepare_interrupts().and_then(|()| {
            let number = reserve_interrupt(news)?;
            bridge.connect_interrupt(entry, number)?;
            NOTIFIERS.lock().push(Notifier {
                bridge: Arc::clone(bridge),
                entry,
                number,
            });
            Ok(())
        });
        if let Err(error) = connected {
            println!("Alloggiamento {} senza avvisi: {error:?}", slot.bridge);
            return None;
        }
        let windows = with_configuration(|configuration| Windows::read(configuration, slot.bridge));
        let state = if present.is_empty() {
            State::Empty
        } else {
            State::Occupied(present)
        };
        with_configuration(|configuration| slot.listen(configuration));
        Some(Self {
            slot,
            windows,
            state,
        })
    }

    /// Reagisce alle novità, finché ce ne sono. Con `is_first` conta anche ciò che è accaduto prima degli avvisi.
    fn check(&mut self, is_first: bool) {
        let mut must_look = is_first;
        loop {
            must_look |= self.release();
            let status = with_configuration(|configuration| self.slot.take_status(configuration));
            let has_news = status.has_changed || status.is_button_pressed;
            if !has_news && !must_look {
                return;
            }
            must_look = false;
            let Status {
                is_button_pressed,
                has_changed,
                is_present,
            } = status;
            match &self.state {
                State::Empty if is_present => self.add(),
                State::Occupied(_) if !is_present => {
                    // Un contatto incerto, o il ripristino del bus, può durare un momento.
                    pause(SETTLE);
                    let status =
                        with_configuration(|configuration| self.slot.take_status(configuration));
                    if status.is_present {
                        continue;
                    }
                    println!("Dispositivo tolto da {} senza preavviso", self.slot.bridge);
                    self.leave(None);
                }
                State::Occupied(_) if is_button_pressed && !has_changed => {
                    println!("Dispositivo in {} da togliere", self.slot.bridge);
                    self.set_power(Power::Leaving);
                    self.leave(Some(time::now() + LEAVE_TIME));
                }
                State::Leaving {
                    devices,
                    limit: Some(_),
                } if !is_present => {
                    // Tolto prima del permesso.
                    let devices = devices.clone();
                    self.lose(devices);
                }
                _ => {}
            }
        }
    }

    /// Chiede a chi usa i dispositivi di lasciarli. Senza `limit` non sono già più raggiungibili.
    fn leave(&mut self, limit: Option<Duration>) {
        let State::Occupied(devices) = &self.state else {
            return;
        };
        let devices = devices.clone();
        if limit.is_none() {
            self.lose(devices);
            return;
        }
        ask_to_leave(&devices);
        self.state = State::Leaving { devices, limit };
    }

    /// I dispositivi non sono più raggiungibili: spegne l'alloggiamento e attende che nessuno li usi più.
    fn lose(&mut self, devices: Vec<Arc<Device>>) {
        for device in &devices {
            device.gone.store(true, Ordering::SeqCst);
        }
        ask_to_leave(&devices);
        self.set_power(Power::Off);
        self.state = State::Leaving {
            devices,
            limit: None,
        };
    }

    /// Conclude un'uscita, se è il momento. Vero se l'alloggiamento si è appena liberato.
    fn release(&mut self) -> bool {
        let State::Leaving { devices, limit } = &self.state else {
            return false;
        };
        let is_used = |device: &Arc<Device>| device.in_use.load(Ordering::SeqCst);
        if devices.iter().any(is_used) {
            if limit.is_some_and(|limit| time::now() >= limit) {
                println!("Dispositivo in {} spento mentre è in uso", self.slot.bridge);
                let devices = devices.clone();
                self.lose(devices);
            }
            return false;
        }
        let devices = devices.clone();
        let must_power_off = limit.is_some();
        for device in &devices {
            device.gone.store(true, Ordering::SeqCst);
        }
        if must_power_off {
            self.set_power(Power::Off);
        }
        for device in &devices {
            isolation::remove_device(device.source());
        }
        if let Some(all) = DEVICES.lock().as_mut() {
            all.list
                .retain(|device| !devices.iter().any(|gone| Arc::ptr_eq(device, gone)));
        }
        println!("Alloggiamento {} libero", self.slot.bridge);
        self.state = State::Empty;
        // Dopo un preavviso il dispositivo può essere ancora nell'alloggiamento, spento: riparte se l'utente preme di
        // nuovo il pulsante. Dopo un'uscita improvvisa può invece essercene già un altro.
        !must_power_off
    }

    fn set_power(&self, power: Power) {
        with_configuration(|configuration| self.slot.set_power(configuration, power));
        wait_until(COMMAND_TIME, || {
            with_configuration(|configuration| self.slot.is_ready(configuration))
        });
    }

    fn add(&mut self) {
        self.set_power(Power::On);
        match self.recognize() {
            Ok(devices) => self.state = State::Occupied(devices),
            Err(refusal) => {
                println!(
                    "Dispositivo in {} non utilizzabile: {refusal:?}",
                    self.slot.bridge
                );
                self.set_power(Power::Off);
            }
        }
    }

    /// Riconosce i dispositivi appena accesi e li aggiunge all'elenco.
    fn recognize(&self) -> Result<Vec<Arc<Device>>, Refusal> {
        let slot = &self.slot;
        wait_until(START_TIME, || {
            with_configuration(|configuration| slot.is_linked(configuration))
        });
        pause(SETTLE);
        let mut addresses = [None; 8];
        wait_until(START_TIME, || {
            addresses = with_configuration(|configuration| slot.functions(configuration));
            addresses[0].is_some()
        });
        let addresses: Vec<Address> = addresses.into_iter().flatten().collect();
        if addresses.is_empty() {
            return Err(Refusal::Silent);
        }
        let bridge = nova_iommu::source(slot.bridge.bus, slot.bridge.device, slot.bridge.function);
        let mut devices = DEVICES.lock();
        let Some(super::Devices {
            configuration,
            list,
        }) = devices.as_mut()
        else {
            return Err(Refusal::Silent);
        };
        for address in &addresses {
            if nova_pci::is_bridge(configuration, *address) {
                return Err(Refusal::HasBridges);
            }
            if !slot.match_messages(configuration, *address) {
                return Err(Refusal::Messages);
            }
        }
        self.windows
            .place(configuration, addresses.iter().copied())
            .map_err(|_| Refusal::NoRoom)?;
        let functions: Vec<_> = addresses
            .iter()
            .filter_map(|address| Function::read(configuration, *address))
            // Le finestre dei collegamenti offrono solo memoria: porte qui le dichiara il dispositivo, e potrebbe mentire.
            .map(|function| Function {
                ports: [None; 6],
                ..function
            })
            .collect();
        let all: Vec<_> = list
            .iter()
            .map(|device| device.function)
            .chain(functions.iter().copied())
            .collect();
        let regions: Vec<_> = all
            .iter()
            .flat_map(|function| {
                let regions = function.regions.into_iter().flatten();
                regions.map(|region| (function.address, region))
            })
            .collect();
        let mut added: Vec<Arc<Device>> = Vec::new();
        println!("Dispositivo collegato in {}:", slot.bridge);
        for function in functions {
            let is_free = |identifier: &u16| {
                let mut used = list.iter().chain(&added);
                used.all(|device| device.identifier != *identifier)
            };
            let Some(identifier) = (1..=u16::MAX).find(is_free) else {
                return Err(Refusal::NoRoom);
            };
            let saved = SavedConfiguration::read(configuration, function.address, &all);
            let device = Device::new(
                configuration,
                function,
                saved,
                identifier,
                Occupied {
                    regions: &regions,
                    ports: &[],
                },
                None,
            );
            added.push(Arc::new(device));
        }
        // In quest'ordine anche altrove: prima i dispositivi, poi le unità che li isolano.
        for (index, device) in added.iter().enumerate() {
            if !isolation::add_device(device.source(), bridge) {
                for device in &added[..index] {
                    isolation::remove_device(device.source());
                }
                return Err(Refusal::NotIsolated);
            }
        }
        list.extend(added.iter().map(Arc::clone));
        Ok(added)
    }
}

fn ask_to_leave(devices: &[Arc<Device>]) {
    for device in devices {
        device.leaving.store(true, Ordering::SeqCst);
        device.waiters.wake_all();
    }
}

/// Attende al massimo il tempo indicato.
fn wait_until(limit: Duration, mut is_done: impl FnMut() -> bool) {
    const STEP: Duration = Duration::from_millis(5);
    let end = time::now() + limit;
    while !is_done() && time::now() < end {
        pause(STEP);
    }
}
