//! Eventi del sistema che hanno un suono.
//!
//! Come per il registro, il programma iniziale non attende mai il servizio dei suoni. Un evento che non si
//! riesce a segnalare subito si perde: in ritardo non indicherebbe più nulla.

use alloc::collections::VecDeque;
use core::time::Duration;

use nova_net_client::Network;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_system_sounds_client::{Error, MAX_LENGTH, Reply, Request, SystemSounds};

use crate::audit::Link;

pub(crate) const STARTED: &str = "alimentazione.avvio";
pub(crate) const UPDATED: &str = "aggiornamenti.completato";
pub(crate) const UPDATE_FAILED: &str = "aggiornamenti.fallito";
pub(crate) const STOPPING: &str = "alimentazione.spegnimento";
pub(crate) const LOGGED_IN: &str = "sessione.accesso";
pub(crate) const LOGGED_OUT: &str = "sessione.uscita";
pub(crate) const LOCKED: &str = "sessione.blocco";
pub(crate) const UNLOCKED: &str = "sessione.sblocco";
/// Prende il posto del suono di blocco, quando lo schermo si blocca perché il computer si sospende.
pub(crate) const SLEEPING: &str = "sessione.sospensione";
pub(crate) const WOKEN: &str = "sessione.risveglio";
pub(crate) const FAILED: &str = "notifiche.errore";
pub(crate) const DISK_CONNECTED: &str = "dispositivi.usb-collegato";
pub(crate) const DISK_REMOVED: &str = "dispositivi.usb-rimosso";
pub(crate) const DISK_REJECTED: &str = "dispositivi.non-riconosciuto";
const NETWORK_LOST: &str = "rete.persa";
const NETWORK_RESTORED: &str = "rete.ripristinata";

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Tempo entro cui un evento ha ancora senso.
const LONGEST: Duration = Duration::from_secs(5);
const MAX_PENDING: usize = 8;
/// Dopo un risveglio la scheda di rete riparte: il suo distacco non è una novità per l'utente.
const CABLE_PAUSE: Duration = Duration::from_secs(10);

pub(crate) struct Signals {
    link: Link,
    /// Eventi, con l'ora in cui sono successi.
    pending: VecDeque<(Duration, &'static str)>,
}

impl Signals {
    pub(crate) fn new() -> Self {
        Self {
            link: Link::Closed,
            pending: VecDeque::new(),
        }
    }

    pub(crate) fn send(&mut self, event: &'static str) {
        if !matches!(self.link, Link::Unavailable) && self.pending.len() < MAX_PENDING {
            self.pending.push_back((nova_rt::now(), event));
        }
    }

    /// Canale da cui si attende una risposta.
    pub(crate) fn handle(&self) -> Option<&Handle> {
        match &self.link {
            Link::Waiting(channel) => Some(&channel.0),
            _ => None,
        }
    }

    /// Risposta del gestore dei servizi a una richiesta di collegamento.
    pub(crate) fn connected(&mut self, channel: Option<Channel>) {
        self.link = channel.map_or(Link::Unavailable, Link::Idle);
    }

    /// Prosegue finché non serve attendere una risposta. Restituisce vero se serve un canale verso il
    /// servizio, da consegnare con [`Self::connected`].
    pub(crate) fn advance(&mut self) -> bool {
        while let Some(&(time, event)) = self.pending.front() {
            let is_late = nova_rt::now().saturating_sub(time) > LONGEST;
            self.link = match core::mem::replace(&mut self.link, Link::Closed) {
                Link::Waiting(channel) => {
                    let sounds = SystemSounds(channel);
                    match sounds.receive(&mut [0; MAX_LENGTH], NOW) {
                        Err(Error::Call(CallError::TimedOut)) => {
                            self.link = Link::Waiting(sounds.0);
                            return false;
                        }
                        Err(Error::Call(_)) => Link::Closed,
                        answer => {
                            match answer {
                                Ok((Reply::Outcome(outcome), _)) => {
                                    log!("Suono {event}: {outcome:?}");
                                }
                                other => {
                                    log!("Suono {event} non accettato: {other:?}");
                                }
                            }
                            self.pending.pop_front();
                            Link::Idle(sounds.0)
                        }
                    }
                }
                Link::Unavailable => {
                    self.link = Link::Unavailable;
                    self.pending.clear();
                    return false;
                }
                link if is_late => {
                    self.link = link;
                    self.pending.pop_front();
                    continue;
                }
                Link::Closed => {
                    self.link = Link::Connecting;
                    return true;
                }
                Link::Connecting => {
                    self.link = Link::Connecting;
                    return false;
                }
                Link::Idle(channel) => {
                    let sounds = SystemSounds(channel);
                    match sounds.send(&Request::Play(event), NOW) {
                        Ok(()) => Link::Waiting(sounds.0),
                        Err(_) => Link::Closed,
                    }
                }
            };
        }
        false
    }
}

enum Watch {
    Closed,
    Connecting,
    /// Il servizio di rete deve consegnare il canale.
    Asking(Network),
    /// Il secondo canale riceve lo stato del cavo a ogni cambiamento.
    Open(Network, Channel),
    Unavailable,
}

/// Cavo di rete.
pub(crate) struct Cable {
    watch: Watch,
    /// Assente finché il servizio di rete non lo comunica. Resta quando il servizio riparte.
    is_connected: Option<bool>,
    /// Ora fino a cui i cambiamenti non hanno un suono.
    silent_until: Duration,
}

impl Cable {
    /// Senza una scheda non c'è nulla da osservare.
    pub(crate) fn new() -> Self {
        Self {
            watch: Watch::Unavailable,
            is_connected: None,
            silent_until: Duration::ZERO,
        }
    }

    /// Da chiamare se il computer ha una scheda di rete utilizzabile.
    pub(crate) fn watch(&mut self) {
        self.watch = Watch::Closed;
    }

    /// Il computer si è risvegliato.
    pub(crate) fn woken(&mut self) {
        self.silent_until = nova_rt::now() + CABLE_PAUSE;
    }

    pub(crate) fn handle(&self) -> Option<&Handle> {
        match &self.watch {
            Watch::Asking(network) => Some(&network.0.0),
            Watch::Open(_, channel) => Some(&channel.0),
            _ => None,
        }
    }

    pub(crate) fn connected(&mut self, channel: Option<Channel>) {
        let network = channel.map(Network);
        self.watch = match network {
            Some(network) if network.request_watch(NOW).is_ok() => Watch::Asking(network),
            Some(_) => Watch::Closed,
            None => Watch::Unavailable,
        };
    }

    /// Come [`Signals::advance`]. Segnala a `signals` ogni cambiamento dopo il primo stato noto.
    pub(crate) fn advance(&mut self, signals: &mut Signals) -> bool {
        loop {
            self.watch = match core::mem::replace(&mut self.watch, Watch::Closed) {
                Watch::Closed => {
                    self.watch = Watch::Connecting;
                    return true;
                }
                Watch::Asking(network) => match network.receive_watch(NOW) {
                    Ok(Ok(channel)) => Watch::Open(network, channel),
                    Err(CallError::TimedOut) => {
                        self.watch = Watch::Asking(network);
                        return false;
                    }
                    Err(_) => Watch::Closed,
                    Ok(Err(error)) => {
                        log!("Stato del cavo di rete non disponibile: {error:?}");
                        Watch::Unavailable
                    }
                },
                Watch::Open(network, channel) => match nova_net_client::read_cable(&channel, NOW) {
                    Ok(is_connected) => {
                        let before = self.is_connected.replace(is_connected);
                        let is_news = before.is_some_and(|before| before != is_connected);
                        if is_news && nova_rt::now() >= self.silent_until {
                            signals.send(if is_connected {
                                NETWORK_RESTORED
                            } else {
                                NETWORK_LOST
                            });
                        }
                        Watch::Open(network, channel)
                    }
                    Err(CallError::TimedOut) => {
                        self.watch = Watch::Open(network, channel);
                        return false;
                    }
                    Err(_) => Watch::Closed,
                },
                other => {
                    self.watch = other;
                    return false;
                }
            };
        }
    }
}
