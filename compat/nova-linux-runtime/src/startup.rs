//! Ciò che chi avvia il programma gli ha consegnato.

use alloc::vec::Vec;

use nova_program::startup::{Kind, MAX_LENGTH, receive};
use nova_rt::ipc::Channel;
use nova_rt::pipe::{Reader, Writer};

use crate::streams::{Stream, Streams};

pub(crate) struct Environment {
    pub(crate) arguments: Vec<Vec<u8>>,
    pub(crate) variables: Vec<Vec<u8>>,
    /// Percorso assoluto e canale.
    pub(crate) folders: Vec<(Vec<u8>, Channel)>,
    pub(crate) streams: Streams,
}

impl Environment {
    /// `None` se i dati non seguono il protocollo.
    pub(crate) fn receive(channel: &Channel) -> Option<Self> {
        let mut environment = Self {
            arguments: Vec::new(),
            variables: Vec::new(),
            folders: Vec::new(),
            streams: Streams([const { Stream::Nothing }; 3]),
        };
        let mut buffer = [0; MAX_LENGTH];
        let mut data = Vec::new();
        loop {
            let (kind, length, handle) = receive(channel, &mut buffer)?;
            data.extend_from_slice(&buffer[..length]);
            if kind == Kind::Part {
                continue;
            }
            let data = core::mem::take(&mut data);
            let streams = &mut environment.streams.0;
            match kind {
                Kind::Argument => environment.arguments.push(data),
                Kind::Variable => environment.variables.push(data),
                Kind::Folder => environment.folders.push((data, Channel(handle?))),
                Kind::Input => streams[0] = Stream::Reader(Reader(handle?)),
                Kind::Output => streams[1] = Stream::Writer(Writer(handle?)),
                Kind::Error => streams[2] = Stream::Writer(Writer(handle?)),
                Kind::End => return Some(environment),
                // Il programma non saprebbe usare i servizi di NOVA OS.
                Kind::Part | Kind::Directory | Kind::Service => {}
            }
        }
    }
}
