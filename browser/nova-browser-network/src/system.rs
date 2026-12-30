//! Il servizio di rete di NOVA OS.

use std::cell::Cell;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use nova_net_client::{Access, Connection, Error, Lookup, Network, Refusal};
use nova_rt::ipc::{Channel, Event, wait};
use nova_rt::{CallError, Rights};

use crate::{Reason, System};

/// La rete, se al browser è permessa.
pub struct Internet {
    /// Oppure perché manca.
    network: Result<Network, Reason>,
    /// Segnalato quando il motore chiede qualcosa.
    called: Event,
}

/// Una connessione, e il canale che annuncia le novità.
pub struct Line {
    connection: Connection,
    news: Channel,
    /// Il servizio l'ha lasciata: non ci saranno altre novità.
    is_left: Cell<bool>,
}

impl Internet {
    /// Una rete per un solo motore, con lo stesso permesso di `network`, che manca se l'utente non lo ha dato.
    ///
    /// # Errors
    ///
    /// Manca la memoria.
    pub fn new(network: Option<&Network>) -> io::Result<Self> {
        let network = network.ok_or(Reason::Forbidden).and_then(|network| {
            // Né in ascolto, né verso la rete di casa, anche se il browser potesse.
            let own = network.share(Access::default());
            own.map_err(|_| Reason::Stopped)
        });
        Ok(Self {
            network,
            called: Event::new().map_err(|_| ErrorKind::OutOfMemory)?,
        })
    }

    fn ask<T>(&self, request: impl FnOnce(&Network) -> Result<T, Error>) -> Result<T, Reason> {
        let network = self.network.as_ref().map_err(|reason| *reason)?;
        request(network).map_err(|error| self.reason(error))
    }

    fn reason(&self, error: Error) -> Reason {
        if let Err(reason) = self.check() {
            return reason;
        }
        match error {
            Error::Refused(Refusal::NoAddress) => Reason::Offline,
            Error::Refused(Refusal::Address) => Reason::Local,
            Error::Refused(Refusal::Name | Refusal::NotFound) => Reason::Unknown,
            Error::Closed => Reason::Closed,
            _ => Reason::Silent,
        }
    }
}

fn describe(error: Error) -> io::Error {
    match error {
        Error::Closed => ErrorKind::ConnectionReset.into(),
        _ => ErrorKind::ConnectionAborted.into(),
    }
}

impl Read for Line {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let received = self.connection.receive(target).map_err(describe)?;
        received.ok_or_else(|| ErrorKind::WouldBlock.into())
    }
}

impl Write for Line {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let sent = self.connection.send(data).map_err(describe)?;
        sent.ok_or_else(|| ErrorKind::WouldBlock.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl System for Internet {
    type Lookup = Lookup;
    type Channel = Line;

    fn waker(&self) -> Box<dyn Fn() + Send> {
        let called = self.called.0.duplicate(Rights::SIGNAL).map(Event);
        Box::new(move || {
            if let Ok(called) = &called {
                // L'altro thread può essere finito.
                let _ = called.signal();
            }
        })
    }

    fn check(&self) -> Result<(), Reason> {
        let network = self.network.as_ref().map_err(|reason| *reason)?;
        let status = network.status().map_err(|_| Reason::Stopped)?;
        let has_address =
            status.address.is_some() || status.addresses_v6.iter().any(Option::is_some);
        if status.is_connected && has_address {
            Ok(())
        } else {
            Err(Reason::Offline)
        }
    }

    fn resolve(&mut self, host: &str) -> Result<Lookup, Reason> {
        self.ask(|network| network.resolve(host))
    }

    fn addresses(&mut self, lookup: &mut Lookup) -> Option<Result<Vec<IpAddr>, Reason>> {
        match lookup.wait(Some(Duration::ZERO)) {
            Err(Error::TimedOut) => None,
            Ok(addresses) => Some(Ok(addresses.as_slice().to_vec())),
            Err(error) => Some(Err(self.reason(error))),
        }
    }

    fn find_keys(&mut self, host: &str) -> Result<Lookup, Reason> {
        self.ask(|network| network.find_keys(host))
    }

    fn keys(&mut self, lookup: &mut Lookup) -> Option<Result<Vec<u8>, Reason>> {
        match lookup.wait_keys(Some(Duration::ZERO)) {
            Err(Error::TimedOut) => None,
            Ok(keys) => Some(Ok(keys.as_slice().to_vec())),
            // Il nome esiste: chi traduce i nomi non ha risposto a questa domanda.
            Err(_) => Some(Err(self.check().err().unwrap_or(Reason::Silent))),
        }
    }

    fn connect(&mut self, address: SocketAddr) -> Result<Line, Reason> {
        let (mut connection, news) = self.ask(|network| network.begin(address))?;
        // Le richieste sono piccole, e la pagina le attende tutte.
        connection
            .set_prompt(true)
            .map_err(|error| self.reason(error))?;
        Ok(Line {
            connection,
            news,
            is_left: Cell::new(false),
        })
    }

    fn is_open(&mut self, line: &mut Line) -> Result<bool, Reason> {
        line.connection
            .is_ready()
            .map_err(|error| self.reason(error))
    }

    fn finish(&mut self, line: &mut Line) {
        // Se la connessione è già chiusa non c'è altro da dire.
        let _ = line.connection.finish();
    }

    fn wait(&mut self, lookups: &[&Lookup], lines: &[&Line], timeout: Option<Duration>) {
        let mut handles = vec![&self.called.0];
        handles.extend(lookups.iter().map(|lookup| &lookup.channel().0));
        let present = lines.iter().filter(|line| !line.is_left.get());
        handles.extend(present.map(|line| &line.news.0));
        // Una novità, la fine dell'attesa e un errore portano tutti a riprovare.
        let _ = wait(&handles, timeout);
        for line in lines {
            loop {
                match line.news.receive(&mut [], Some(Duration::ZERO)) {
                    Ok(_) => {}
                    Err(CallError::TimedOut) => break,
                    Err(_) => {
                        line.is_left.set(true);
                        break;
                    }
                }
            }
        }
    }
}
