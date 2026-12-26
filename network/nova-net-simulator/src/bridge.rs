//! Ponte verso una porta di chi si collega, per provare le connessioni in ingresso.

use smoltcp::iface::{Interface, SocketHandle, SocketSet};
use smoltcp::socket::tcp::{Socket, SocketBuffer, State};
use smoltcp::wire::IpEndpoint;

use crate::BRIDGE;

/// Prima porta locale delle connessioni aperte dal ponte.
const FIRST_PORT: u16 = 40_000;
/// Ponti contemporanei.
const COUNT: usize = 8;

struct Pair {
    /// Connessione ricevuta.
    near: SocketHandle,
    /// Connessione aperta verso lo stesso computer.
    far: SocketHandle,
    is_linked: bool,
}

pub(crate) struct Bridge {
    pairs: Vec<Pair>,
    next_port: u16,
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Bridge {
    pub(crate) fn new(sockets: &mut SocketSet<'static>) -> Self {
        let buffer = || SocketBuffer::new(vec![0; 8192]);
        let mut add = || sockets.add(Socket::new(buffer(), buffer()));
        let pairs = (0..COUNT).map(|_| Pair {
            near: add(),
            far: add(),
            is_linked: false,
        });
        Self {
            pairs: pairs.collect(),
            next_port: FIRST_PORT,
        }
    }

    pub(crate) fn poll(&mut self, interface: &mut Interface, sockets: &mut SocketSet<'static>) {
        for pair in &mut self.pairs {
            let near = sockets.get_mut::<Socket<'_>>(pair.near);
            if !pair.is_linked {
                if !near.is_open() {
                    near.listen(BRIDGE).unwrap();
                }
                if near.recv_queue() < 2 {
                    continue;
                }
                let mut port = [0; 2];
                near.recv_slice(&mut port).unwrap();
                let address = near.remote_endpoint().unwrap().addr;
                let remote = IpEndpoint::new(address, u16::from_le_bytes(port));
                let local = self.next_port;
                self.next_port = local.checked_add(1).unwrap_or(FIRST_PORT);
                let far = sockets.get_mut::<Socket<'_>>(pair.far);
                far.connect(interface.context(), remote, local).unwrap();
                pair.is_linked = true;
            }
            transfer(sockets, pair.near, pair.far);
            transfer(sockets, pair.far, pair.near);
            // Una connessione rifiutata o interrotta interrompe anche l'altra, a meno che non si stia già
            // concludendo.
            for (this, other) in [(pair.near, pair.far), (pair.far, pair.near)] {
                let is_closed = sockets.get::<Socket<'_>>(this).state() == State::Closed;
                let other = sockets.get_mut::<Socket<'_>>(other);
                if is_closed && !matches!(other.state(), State::LastAck | State::Closing) {
                    other.abort();
                }
            }
            pair.is_linked = [pair.near, pair.far]
                .iter()
                .any(|handle| sockets.get::<Socket<'_>>(*handle).is_open());
        }
    }
}

fn transfer(sockets: &mut SocketSet<'static>, from: SocketHandle, to: SocketHandle) {
    let target = sockets.get::<Socket<'_>>(to);
    let room = if target.can_send() {
        target.send_capacity() - target.send_queue()
    } else {
        0
    };
    let source = sockets.get_mut::<Socket<'_>>(from);
    let mut data = vec![0; room];
    let count = source.recv_slice(&mut data).unwrap_or(0);
    let has_ended = source.recv_queue() == 0
        && matches!(
            source.state(),
            State::CloseWait | State::LastAck | State::Closing | State::TimeWait
        );
    let target = sockets.get_mut::<Socket<'_>>(to);
    if count > 0 {
        // C'è posto, come controllato sopra.
        let _ = target.send_slice(&data[..count]);
    }
    if has_ended && target.may_send() {
        target.close();
    }
}
