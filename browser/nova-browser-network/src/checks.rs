//! Certificati revocati prima della scadenza: si chiede l'elenco a chi li garantisce, una volta per ogni certificato.
//!
//! **Se l'elenco non arriva il sito si apre lo stesso.** Altrimenti basterebbe un guasto di chi garantisce i certificati per
//! fermare migliaia di siti. Vedere la decisione 0401.

use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use nova_tls::Client;
use nova_tls::revocation::{Certificate, Place, read_list};

use crate::{Reason, System, is_public};

/// Quanto un sito attende la risposta. L'elenco continua ad arrivare, e vale per le connessioni successive.
pub(crate) const PATIENCE: Duration = Duration::from_secs(3);
/// Tempo per avere un elenco.
const LIMIT: Duration = Duration::from_secs(30);
/// Attesa di un server che ha anche altri indirizzi.
const ANSWER_WITH_OTHERS: Duration = Duration::from_secs(5);
/// Elenchi chiesti insieme. Le connessioni dei siti ne lasciano altrettante libere.
pub(crate) const MAX_ASKED: usize = 4;
/// Richieste in attesa: oltre, si rinuncia a controllare.
const MAX_WAITING: usize = 64;
/// Le autorità cambiano i propri elenchi ogni poche ore.
const LIFETIME: Duration = Duration::from_secs(3600);
/// Dopo un elenco che non è arrivato si riprova, ma non a ogni connessione.
const LIFETIME_WITHOUT: Duration = Duration::from_secs(300);
/// Oltre si ricomincia da capo: costa solo qualche domanda in più.
const MAX_KNOWN: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// L'elenco non è ancora arrivato.
    Pending,
    /// Non è revocato, o non si può sapere.
    Accepted,
    Revoked,
}

enum Stage<S: System> {
    /// Attende che ci sia posto.
    Queued,
    Resolving(S::Lookup),
    /// Con gli altri indirizzi da provare.
    Connecting(S::Channel, VecDeque<IpAddr>),
    /// Con i byte della richiesta già partiti e quelli arrivati.
    Receiving(S::Channel, usize, Vec<u8>),
}

struct Fetch<S: System> {
    certificate: Certificate,
    place: Place,
    stage: Stage<S>,
    /// Inizio, e inizio di questa fase.
    since: Instant,
    entered: Instant,
}

pub(crate) struct Checks<S: System> {
    client: Client,
    fetches: Vec<Fetch<S>>,
    known: HashMap<Certificate, (Instant, Option<bool>)>,
}

/// L'elenco non arriverà.
struct Lost;

impl From<Reason> for Lost {
    fn from(_: Reason) -> Self {
        Self
    }
}

impl<S: System> Fetch<S> {
    fn enter(&mut self, stage: Stage<S>) {
        self.stage = stage;
        self.entered = Instant::now();
    }

    fn deadline(&self) -> Option<Instant> {
        match &self.stage {
            Stage::Queued => None,
            Stage::Connecting(_, others) if !others.is_empty() => {
                Some(self.entered + ANSWER_WITH_OTHERS)
            }
            _ => Some(self.since + LIMIT),
        }
    }

    fn begin(&mut self, system: &mut S) -> Result<(), Lost> {
        self.since = Instant::now();
        if let Ok(address) = self.place.host.parse() {
            return self.connect(system, VecDeque::from([address]));
        }
        let lookup = system.resolve(&self.place.host)?;
        self.enter(Stage::Resolving(lookup));
        Ok(())
    }

    /// L'indirizzo è scritto da altri: come per i siti, non deve portare nella rete di casa.
    fn connect(&mut self, system: &mut S, mut addresses: VecDeque<IpAddr>) -> Result<(), Lost> {
        while let Some(address) = addresses.pop_front() {
            if is_public(address)
                && let Ok(channel) = system.connect(SocketAddr::new(address, self.place.port))
            {
                self.enter(Stage::Connecting(channel, addresses));
                return Ok(());
            }
        }
        Err(Lost)
    }

    /// Fa ciò che si può senza attendere, e dice se qualcosa è cambiato. Alla fine restituisce l'elenco.
    fn step(&mut self, system: &mut S) -> Result<(bool, Option<Vec<u8>>), Lost> {
        let is_late = self.deadline().is_some_and(|end| Instant::now() >= end);
        let request = self.place.request();
        match &mut self.stage {
            Stage::Queued => {}
            Stage::Resolving(lookup) => {
                if let Some(addresses) = system.addresses(lookup) {
                    self.connect(system, addresses?.into())?;
                    return Ok((true, None));
                }
            }
            Stage::Connecting(channel, others) => match system.is_open(channel) {
                Ok(true) => {
                    let stage = std::mem::replace(&mut self.stage, Stage::Queued);
                    if let Stage::Connecting(channel, _) = stage {
                        self.enter(Stage::Receiving(channel, 0, Vec::new()));
                    }
                    return Ok((true, None));
                }
                Ok(false) if !is_late => {}
                _ => {
                    let others = std::mem::take(others);
                    self.connect(system, others)?;
                    return Ok((true, None));
                }
            },
            Stage::Receiving(channel, sent, received) => {
                let mut has_moved = false;
                while let rest @ [_, ..] = &request.as_bytes()[*sent..] {
                    match channel.write(rest) {
                        Ok(0) => return Err(Lost),
                        Ok(count) => {
                            *sent += count;
                            has_moved = true;
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                        Err(_) => return Err(Lost),
                    }
                }
                // Una parte per volta: intanto le pagine devono continuare ad arrivare.
                let mut part = [0; 16 << 10];
                match channel.read(&mut part) {
                    Ok(count) => {
                        received.extend_from_slice(&part[..count]);
                        has_moved = true;
                        if let Some(list) = read_list(received, count == 0).ok_or(Lost)? {
                            return Ok((true, Some(list)));
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => return Err(Lost),
                }
                if !is_late {
                    return Ok((has_moved, None));
                }
            }
        }
        if is_late {
            Err(Lost)
        } else {
            Ok((false, None))
        }
    }
}

impl<S: System> Checks<S> {
    pub(crate) fn new(client: Client) -> Self {
        Self {
            client,
            fetches: Vec::new(),
            known: HashMap::new(),
        }
    }

    /// Ciò che si sa di un certificato. La prima volta comincia a chiedere.
    pub(crate) fn ask(&mut self, certificate: Certificate) -> Verdict {
        if let Some((since, is_revoked)) = self.known.get(&certificate) {
            let lifetime = if is_revoked.is_some() {
                LIFETIME
            } else {
                LIFETIME_WITHOUT
            };
            if since.elapsed() < lifetime {
                return if *is_revoked == Some(true) {
                    Verdict::Revoked
                } else {
                    Verdict::Accepted
                };
            }
        }
        if self
            .fetches
            .iter()
            .any(|fetch| fetch.certificate == certificate)
        {
            return Verdict::Pending;
        }
        let place = certificate.list();
        let Some(place) = place.filter(|_| self.fetches.len() < MAX_WAITING) else {
            return Verdict::Accepted;
        };
        let now = Instant::now();
        self.fetches.push(Fetch {
            certificate,
            place,
            stage: Stage::Queued,
            since: now,
            entered: now,
        });
        Verdict::Pending
    }

    /// Porta avanti le richieste. `resolving` è quanti nomi si possono ancora cercare. Dice se qualcosa è cambiato.
    pub(crate) fn step(&mut self, system: &mut S, mut resolving: usize) -> bool {
        let started = |fetch: &&Fetch<S>| !matches!(fetch.stage, Stage::Queued);
        let mut room = MAX_ASKED.saturating_sub(self.fetches.iter().filter(started).count());
        let mut has_moved = false;
        let mut index = 0;
        while let Some(fetch) = self.fetches.get_mut(index) {
            let result = if matches!(fetch.stage, Stage::Queued) && room > 0 && resolving > 0 {
                room -= 1;
                resolving -= 1;
                fetch.begin(system).map(|()| (true, None))
            } else {
                fetch.step(system)
            };
            let is_revoked = match result {
                Ok((moved, None)) => {
                    has_moved |= moved;
                    index += 1;
                    continue;
                }
                Ok((_, Some(list))) => self.client.is_revoked(&fetch.certificate, list),
                Err(Lost) => None,
            };
            let fetch = self.fetches.remove(index);
            if self.known.len() >= MAX_KNOWN {
                self.known.clear();
            }
            self.known
                .insert(fetch.certificate, (Instant::now(), is_revoked));
            has_moved = true;
        }
        has_moved
    }

    /// Quanti nomi cerca ora.
    pub(crate) fn resolving(&self) -> usize {
        let fetches = self.fetches.iter();
        fetches
            .filter(|fetch| matches!(fetch.stage, Stage::Resolving(_)))
            .count()
    }

    /// Ciò di cui attende novità, e fino a quando.
    pub(crate) fn wait<'a>(
        &'a self,
        lookups: &mut Vec<&'a S::Lookup>,
        channels: &mut Vec<&'a S::Channel>,
    ) -> Option<Instant> {
        for fetch in &self.fetches {
            match &fetch.stage {
                Stage::Queued => {}
                Stage::Resolving(lookup) => lookups.push(lookup),
                Stage::Connecting(channel, _) | Stage::Receiving(channel, ..) => {
                    channels.push(channel);
                }
            }
        }
        self.fetches.iter().filter_map(Fetch::deadline).min()
    }
}
