//! La rete di Linux, per le prove: riprova di continuo invece di attendere una novità.

use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use std::{env, mem};

use crate::{Reason, System};

const LIMIT: Duration = Duration::from_secs(20);

/// I nomi indicati portano a server su questo computer. Gli altri, se c'è un intermediario HTTP, passano da lui.
#[derive(Clone, Default)]
pub struct Local {
    pub servers: HashMap<(String, u16), SocketAddr>,
    pub proxy: Option<SocketAddr>,
    /// Perché ora non si può usare: il cavo è staccato, o manca il permesso.
    pub obstacle: Obstacle,
    /// Chiavi che i siti pubblicano per far nascondere il proprio nome.
    pub keys: HashMap<String, Vec<u8>>,
    /// Un nome di cui si trova l'indirizzo ma non si sa se abbia chiavi.
    pub silent: Option<String>,
    /// Nomi tradotti finora. Ognuno ha un indirizzo inventato, tra quelli riservati agli esempi.
    names: Vec<String>,
}

/// Ciò che si cerca di un nome, già trovato.
pub enum Lookup {
    Address(IpAddr),
    Keys(Vec<u8>),
}

/// Una connessione, muta finché la rete non si può usare.
pub struct Line {
    stream: TcpStream,
    obstacle: Obstacle,
}

impl Line {
    fn check(&self) -> io::Result<()> {
        look(&self.obstacle).map_err(|_| ErrorKind::WouldBlock.into())
    }
}

impl Read for Line {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.stream.read(target)
    }
}

impl Write for Line {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.stream.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

type Obstacle = Arc<Mutex<Option<Reason>>>;

fn look(obstacle: &Obstacle) -> Result<(), Reason> {
    let obstacle = *obstacle.lock().unwrap_or_else(PoisonError::into_inner);
    obstacle.map_or(Ok(()), Err)
}

impl Local {
    /// Tutta Internet, attraverso l'intermediario indicato da `HTTPS_PROXY`. `None` se manca o non è un indirizzo.
    #[must_use]
    pub fn through_proxy() -> Option<Self> {
        let proxy = env::var("HTTPS_PROXY").ok()?;
        let proxy = proxy.strip_prefix("http://")?.trim_end_matches('/');
        Some(Self {
            proxy: Some(proxy.replace("localhost", "127.0.0.1").parse().ok()?),
            ..Self::default()
        })
    }

    /// Si collega a un sito.
    ///
    /// # Errors
    ///
    /// Il sito non risponde, o l'intermediario non lo consente.
    pub fn open(&self, name: &str, port: u16) -> io::Result<TcpStream> {
        if let Some(address) = self.servers.get(&(name.to_owned(), port)) {
            return TcpStream::connect(address);
        }
        // L'intermediario trasporta solo dati cifrati: il resto lo rifiuterebbe.
        let proxy = self.proxy.filter(|_| port == 443);
        let proxy = proxy.ok_or(ErrorKind::ConnectionRefused)?;
        let mut stream = TcpStream::connect(proxy)?;
        stream.set_read_timeout(Some(LIMIT))?;
        let request = format!("CONNECT {name}:{port} HTTP/1.1\r\nHost: {name}:{port}\r\n\r\n");
        stream.write_all(request.as_bytes())?;
        // Un byte alla volta: ciò che segue la riga vuota è del server.
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte)?;
            answer.push(byte[0]);
        }
        if !answer.starts_with(b"HTTP/1.1 200") && !answer.starts_with(b"HTTP/1.0 200") {
            return Err(ErrorKind::ConnectionRefused.into());
        }
        Ok(stream)
    }
}

impl System for Local {
    type Lookup = Lookup;
    type Channel = Line;

    fn waker(&self) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }

    fn check(&self) -> Result<(), Reason> {
        look(&self.obstacle)
    }

    fn resolve(&mut self, host: &str) -> Result<Lookup, Reason> {
        self.check()?;
        let is_known = self.servers.keys().any(|(name, _)| name == host);
        if !is_known && self.proxy.is_none() {
            return Err(Reason::Unknown);
        }
        // Un nome che nelle prove indica un dispositivo di casa.
        if host == "casa.prova" {
            return Ok(Lookup::Address(Ipv4Addr::new(192, 168, 1, 1).into()));
        }
        let known = self.names.iter().position(|name| name == host);
        let index = known.unwrap_or_else(|| {
            self.names.push(host.to_owned());
            self.names.len() - 1
        });
        let address = Ipv4Addr::new(203, 0, 113, index as u8);
        Ok(Lookup::Address(address.into()))
    }

    fn addresses(&mut self, lookup: &mut Lookup) -> Option<Result<Vec<IpAddr>, Reason>> {
        Some(match lookup {
            Lookup::Address(address) => Ok(vec![*address]),
            Lookup::Keys(_) => Err(Reason::Unknown),
        })
    }

    fn find_keys(&mut self, host: &str) -> Result<Lookup, Reason> {
        self.check()?;
        if self.silent.as_deref() == Some(host) {
            return Err(Reason::Silent);
        }
        Ok(Lookup::Keys(
            self.keys.get(host).cloned().unwrap_or_default(),
        ))
    }

    fn keys(&mut self, lookup: &mut Lookup) -> Option<Result<Vec<u8>, Reason>> {
        Some(match lookup {
            Lookup::Keys(keys) => Ok(mem::take(keys)),
            Lookup::Address(_) => Err(Reason::Unknown),
        })
    }

    fn connect(&mut self, address: SocketAddr) -> Result<Line, Reason> {
        self.check()?;
        let IpAddr::V4(ip) = address.ip() else {
            return Err(Reason::Silent);
        };
        let index = usize::from(ip.octets()[3]);
        let name = self.names.get(index).ok_or(Reason::Silent)?;
        let stream = self.open(name, address.port()).map_err(|error| {
            if error.kind() == ErrorKind::ConnectionRefused {
                Reason::Closed
            } else {
                Reason::Silent
            }
        })?;
        stream.set_nonblocking(true).map_err(|_| Reason::Silent)?;
        Ok(Line {
            stream,
            obstacle: Arc::clone(&self.obstacle),
        })
    }

    fn is_open(&mut self, _: &mut Line) -> Result<bool, Reason> {
        Ok(true)
    }

    fn finish(&mut self, line: &mut Line) {
        // L'altra parte può averla già chiusa.
        let _ = line.stream.shutdown(std::net::Shutdown::Write);
    }

    fn wait(&mut self, _: &[&Lookup], _: &[&Line], timeout: Option<Duration>) {
        let pause = Duration::from_millis(2);
        thread::sleep(timeout.map_or(pause, |timeout| timeout.min(pause)));
    }
}
