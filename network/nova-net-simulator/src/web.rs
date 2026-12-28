//! Server HTTP, a cui le risposte le dà chi usa il router.

use smoltcp::iface::{SocketHandle, SocketSet};
use smoltcp::socket::tcp::{Socket, SocketBuffer};

/// Porta su cui risponde.
pub const PORT: u16 = 80;
/// Connessioni contemporanee.
const COUNT: usize = 4;
/// Una richiesta più lunga viene interrotta.
const MAX_REQUEST: usize = 8192;

/// Riceve una richiesta, fino alla riga vuota, e restituisce la risposta completa.
pub type Answer = Box<dyn FnMut(&[u8]) -> Vec<u8> + Send>;

struct Connection {
    handle: SocketHandle,
    request: Vec<u8>,
    /// Risposta, e quanti suoi byte sono partiti.
    response: Option<(Vec<u8>, usize)>,
}

pub(crate) struct Server {
    answer: Answer,
    connections: Vec<Connection>,
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Server {
    pub(crate) fn new(sockets: &mut SocketSet<'static>, answer: Answer) -> Self {
        let buffer = |length| SocketBuffer::new(vec![0; length]);
        let connections = (0..COUNT).map(|_| Connection {
            handle: sockets.add(Socket::new(buffer(MAX_REQUEST), buffer(1 << 16))),
            request: Vec::new(),
            response: None,
        });
        Self {
            answer,
            connections: connections.collect(),
        }
    }

    /// Una richiesta per connessione, che poi si chiude.
    pub(crate) fn poll(&mut self, sockets: &mut SocketSet<'static>) {
        for connection in &mut self.connections {
            let socket = sockets.get_mut::<Socket<'_>>(connection.handle);
            if !socket.is_open() {
                connection.request.clear();
                connection.response = None;
                socket.listen(PORT).unwrap();
            }
            if connection.response.is_none() {
                while socket.can_recv() {
                    let read = |data: &mut [u8]| (data.len(), data.to_vec());
                    connection.request.extend(socket.recv(read).unwrap());
                }
                if connection.request.ends_with(b"\r\n\r\n") {
                    connection.response = Some(((self.answer)(&connection.request), 0));
                } else if connection.request.len() > MAX_REQUEST || !socket.may_recv() {
                    // In attesa di qualcuno non c'è nulla da interrompere.
                    if !socket.is_listening() && socket.may_send() {
                        socket.abort();
                    }
                    continue;
                }
            }
            if let Some((response, sent)) = &mut connection.response
                && socket.may_send()
            {
                *sent += socket.send_slice(&response[*sent..]).unwrap();
                if *sent == response.len() {
                    socket.close();
                }
            }
        }
    }
}
