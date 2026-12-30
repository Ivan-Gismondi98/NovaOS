//! Il canale con cui un servizio traduce i nomi al posto di quello di rete.

use core::time::Duration;

use nova_net_protocol::{MAX_LENGTH, PROTOCOL, Request, reply};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};

pub use nova_net_protocol::names::{Answer, Order, State, TRANSLATOR, Wanted};

use crate::{Error, Network, refusal};

impl Network {
    /// Chiede il canale da cui arrivano gli [`Order`]. Lo ottiene solo [`TRANSLATOR`].
    pub fn serve_names(&self) -> Result<Channel, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Names, &mut answer)?;
        match (received.kind, received.handles) {
            (reply::NAMES, [Some(channel), None, None, None]) => Ok(Channel(channel)),
            _ => Err(refusal(received.kind, &answer[..received.length])),
        }
    }
}

pub fn send_answer(
    channel: &Channel,
    answer: &Answer,
    timeout: Option<Duration>,
) -> Result<(), CallError> {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = answer.encode(&mut data);
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        ..Message::default()
    };
    channel.send(&mut message, timeout)
}
