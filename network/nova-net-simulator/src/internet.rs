//! Collegamento tra chi usa la rete simulata e server veri, uno per ogni nome.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::Duration;

use smoltcp::iface::{SocketHandle, SocketSet};
use smoltcp::socket::tcp::{Socket, SocketBuffer, State};
use smoltcp::wire::IpAddress;

/// Si collega al server di un nome, a una porta. Può attendere: ogni connessione ha il proprio thread.
pub type Dial = Arc<dyn Fn(&str, u16) -> io::Result<TcpStream> + Send + Sync>;

const PORTS: [u16; 2] = [80, 443];
/// Connessioni contemporanee per ogni porta, comprese quelle che si stanno chiudendo: una pagina ne può aprire decine di
/// seguito.
const COUNT: usize = 64;
const BUFFER: usize = 64 << 10;
/// Ogni quanto guardare se i server hanno risposto.
const PAUSE: Duration = Duration::from_millis(2);

enum Far {
    Nothing,
    Dialing(Receiver<io::Result<TcpStream>>),
    Open(TcpStream),
}

struct Line {
    near: SocketHandle,
    port: u16,
    far: Far,
    /// Dati del server non ancora consegnati, e se ne arriveranno altri.
    waiting: Vec<u8>,
    has_ended: bool,
    has_finished: bool,
}

pub(crate) struct Internet {
    dial: Dial,
    lines: Vec<Line>,
    /// Il nome in posizione `n` ha l'indirizzo 203.0.113.`n`, tra quelli riservati agli esempi.
    names: Vec<String>,
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Internet {
    pub(crate) fn new(sockets: &mut SocketSet<'static>, dial: Dial) -> Self {
        let buffer = || SocketBuffer::new(vec![0; BUFFER]);
        let ports = PORTS.iter().flat_map(|port| [*port; COUNT]);
        let lines = ports.map(|port| Line {
            near: sockets.add(Socket::new(buffer(), buffer())),
            port,
            far: Far::Nothing,
            waiting: Vec::new(),
            has_ended: false,
            has_finished: false,
        });
        Self {
            dial,
            lines: lines.collect(),
            names: Vec::new(),
        }
    }

    /// Indirizzo di un sito, che manca se il sito non esiste. `None` per i nomi delle altre prove.
    pub(crate) fn find(&mut self, name: &str) -> Option<Option<Ipv4Addr>> {
        if name == crate::sites::HOME || !name.contains('.') {
            return None;
        }
        // Gli altri nomi, fuori dalle prove, li conosce chi si collega.
        if name.ends_with(".prova") && !crate::sites::Sites::has(name) {
            return Some(None);
        }
        let known = self.names.iter().position(|known| known == name);
        let index = known.unwrap_or_else(|| {
            self.names.push(name.into());
            self.names.len() - 1
        });
        Some(Some(Ipv4Addr::new(
            203,
            0,
            113,
            u8::try_from(index).unwrap(),
        )))
    }

    /// Tempo massimo prima della prossima chiamata di [`Self::poll`].
    pub(crate) fn next_poll(&self) -> Option<Duration> {
        let mut lines = self.lines.iter();
        lines
            .any(|line| !matches!(line.far, Far::Nothing))
            .then_some(PAUSE)
    }

    pub(crate) fn poll(&mut self, sockets: &mut SocketSet<'static>) {
        for line in &mut self.lines {
            let near = sockets.get_mut::<Socket<'_>>(line.near);
            if !near.is_open() {
                line.far = Far::Nothing;
                line.waiting.clear();
                (line.has_ended, line.has_finished) = (false, false);
                near.listen(line.port).unwrap();
            }
            match &line.far {
                Far::Nothing if near.state() == State::Established => {
                    let Some(IpAddress::Ipv4(address)) =
                        near.local_endpoint().map(|local| local.addr)
                    else {
                        near.abort();
                        continue;
                    };
                    let [a, b, c, index] = address.octets();
                    let name = self.names.get(usize::from(index));
                    let Some(name) = name.filter(|_| [a, b, c] == [203, 0, 113]).cloned() else {
                        near.abort();
                        continue;
                    };
                    let (sender, receiver) = channel();
                    let (dial, port) = (Arc::clone(&self.dial), line.port);
                    thread::spawn(move || {
                        let stream = dial(&name, port).and_then(|stream| {
                            stream.set_nonblocking(true)?;
                            Ok(stream)
                        });
                        // Chi l'ha chiesta può averla già chiusa.
                        let _ = sender.send(stream);
                    });
                    line.far = Far::Dialing(receiver);
                }
                Far::Dialing(receiver) => match receiver.try_recv() {
                    Ok(Ok(stream)) => line.far = Far::Open(stream),
                    Err(TryRecvError::Empty) => {}
                    _ => near.abort(),
                },
                _ => {}
            }
            if transfer(line, near).is_err() {
                near.abort();
            }
        }
    }
}

fn transfer(line: &mut Line, near: &mut Socket<'_>) -> io::Result<()> {
    let Far::Open(far) = &mut line.far else {
        return Ok(());
    };
    while near.can_recv() {
        let mut result = Ok(());
        let sent = near.recv(|data| match far.write(data) {
            Ok(count) => (count, count > 0),
            Err(error) => {
                if error.kind() != ErrorKind::WouldBlock {
                    result = Err(error);
                }
                (0, false)
            }
        });
        result?;
        if !sent.unwrap_or(false) {
            break;
        }
    }
    if near.state() == State::CloseWait && near.recv_queue() == 0 && !line.has_finished {
        line.has_finished = true;
        far.shutdown(Shutdown::Write)?;
    }
    loop {
        if line.waiting.is_empty() && !line.has_ended {
            let mut buffer = vec![0; BUFFER];
            match far.read(&mut buffer) {
                Ok(0) => line.has_ended = true,
                Ok(count) => {
                    buffer.truncate(count);
                    line.waiting = buffer;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        if line.waiting.is_empty() {
            if line.has_ended && near.may_send() {
                near.close();
            }
            return Ok(());
        }
        if !near.can_send() {
            return Ok(());
        }
        let count = near.send_slice(&line.waiting).unwrap_or(0);
        line.waiting.drain(..count);
        if count == 0 {
            return Ok(());
        }
    }
}
