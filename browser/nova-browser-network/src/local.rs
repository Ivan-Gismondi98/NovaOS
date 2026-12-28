//! La rete di Linux, per le prove: riprova di continuo invece di attendere una novità.

use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::thread;
use std::time::Duration;

use crate::{Reason, System};

const LIMIT: Duration = Duration::from_secs(20);

/// I nomi indicati portano a server su questo computer. Gli altri, se c'è un intermediario HTTP, passano da lui.
#[derive(Clone, Default)]
pub struct Local {
    pub servers: HashMap<(String, u16), SocketAddr>,
    pub proxy: Option<SocketAddr>,
    /// Nomi tradotti finora. Ognuno ha un indirizzo inventato, tra quelli riservati agli esempi.
    names: Vec<String>,
}

impl Local {
    fn open(&self, name: &str, port: u16) -> io::Result<TcpStream> {
        if let Some(address) = self.servers.get(&(name.to_owned(), port)) {
            return TcpStream::connect(address);
        }
        let proxy = self.proxy.ok_or(ErrorKind::ConnectionRefused)?;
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
    type Lookup = IpAddr;
    type Channel = TcpStream;

    fn waker(&self) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }

    fn resolve(&mut self, host: &str) -> Result<IpAddr, Reason> {
        let is_known = self.servers.keys().any(|(name, _)| name == host);
        if !is_known && self.proxy.is_none() {
            return Err(Reason::Unknown);
        }
        // Un nome che nelle prove indica un dispositivo di casa.
        if host == "casa.prova" {
            return Ok(Ipv4Addr::new(192, 168, 1, 1).into());
        }
        let known = self.names.iter().position(|name| name == host);
        let index = known.unwrap_or_else(|| {
            self.names.push(host.to_owned());
            self.names.len() - 1
        });
        Ok(Ipv4Addr::new(203, 0, 113, index as u8).into())
    }

    fn addresses(&mut self, lookup: &mut IpAddr) -> Option<Result<Vec<IpAddr>, Reason>> {
        Some(Ok(vec![*lookup]))
    }

    fn connect(&mut self, address: SocketAddr) -> Result<TcpStream, Reason> {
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
        Ok(stream)
    }

    fn is_open(&mut self, _: &mut TcpStream) -> Result<bool, Reason> {
        Ok(true)
    }

    fn finish(&mut self, channel: &mut TcpStream) {
        // L'altra parte può averla già chiusa.
        let _ = channel.shutdown(std::net::Shutdown::Write);
    }

    fn wait(&mut self, _: &[&IpAddr], _: &[&TcpStream], timeout: Option<Duration>) {
        let pause = Duration::from_millis(2);
        thread::sleep(timeout.map_or(pause, |timeout| timeout.min(pause)));
    }
}
