//! Consegna a eSpeak NG i dati contenuti nel programma.

use std::thread;

use nova_file_protocol::{Access, Error, MAX_LENGTH, PROTOCOL, Reply, Request};
use nova_file_server::{Memory, Outcome, Server};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_service::Resources;

use nova_voice::folder::{Files, Folder};

use crate::service::{Problem, Source};

macro_rules! files {
    ($($path:literal),*) => {
        &[$(($path, include_bytes!(concat!(env!("NOVA_VOCE"), "/", $path)))),*]
    };
}

/// Gli stessi di `examples/dati.rs`.
const FILES: Files = files![
    "intonations",
    "it_dict",
    "lang/roa/it",
    "phondata",
    "phonindex",
    "phontab"
];

/// I dati sono nel programma.
pub(crate) struct Program;

impl Source for Program {
    const HAS_RESOURCES: bool = false;

    fn open(_: Resources) -> Result<Handle, Problem> {
        let [near, far] = Channel::pair().map_err(Problem::Call)?;
        let server = move || {
            // Finisce quando nessuno usa più la cartella.
            let _ = serve(&near);
        };
        let server = thread::Builder::new().spawn(server);
        server.map_err(Problem::Folder)?;
        Ok(far.0)
    }
}

struct ClientMemory(Mapping);

impl Memory for ClientMemory {
    fn length(&self) -> usize {
        self.0.length()
    }

    fn is_writable(&self) -> bool {
        self.0.is_writable()
    }

    fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }

    fn write(&self, offset: usize, source: &[u8]) {
        self.0.write(offset, source);
    }
}

/// Risponde al solo client, finché non chiude il canale.
fn serve(channel: &Channel) -> Result<(), CallError> {
    let mut server = Server::new(Folder(FILES));
    let Ok(mut client) = server.connect(b"", Access::READ) else {
        return Ok(());
    };
    let mut memory = None;
    let mut buffer = [0; MAX_LENGTH];
    loop {
        let received = channel.receive(&mut buffer, None)?;
        if received.protocol != PROTOCOL {
            return Ok(());
        }
        let reply = match Request::decode(received.kind, &buffer[..received.length]) {
            Some(Request::Attach) => {
                let [handle, ..] = received.handles;
                memory = handle
                    .and_then(|handle| SharedMemory(handle).map(true).ok())
                    .map(ClientMemory);
                match memory {
                    Some(_) => Reply::Done,
                    None => Reply::Error(Error::Request),
                }
            }
            None | Some(Request::Share { .. }) => Reply::Error(Error::Request),
            Some(request) => {
                let memory = memory.as_ref().map(|memory| memory as &dyn Memory);
                match server.handle(&mut client, request, memory) {
                    Outcome::Reply(reply) => reply,
                    // Solo dopo [`Request::Share`].
                    Outcome::Shared(other) => {
                        server.disconnect(other);
                        Reply::Error(Error::Request)
                    }
                }
            }
        };
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = reply.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        channel.send(&mut message, None)?;
    }
}
