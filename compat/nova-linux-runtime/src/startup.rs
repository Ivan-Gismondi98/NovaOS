//! Ciò che chi avvia il programma gli ha consegnato.

use alloc::vec::Vec;

use nova_audio_client::Audio;
use nova_display_client::Door;
use nova_linux_abi::SHARED_SERVICE;
use nova_net_client::{Network, SERVICE};
use nova_program::startup::{Kind, MAX_LENGTH, receive};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::SharedMemory;
use nova_rt::pipe::{Reader, Writer};

use crate::files::Source;

/// Descrizione di un file aperto, vedere `Files::inheritance`, con l'eventuale capo di un flusso.
pub(crate) type Inherited = (Vec<u8>, Option<Handle>);

pub(crate) struct Environment {
    pub(crate) arguments: Vec<Vec<u8>>,
    pub(crate) variables: Vec<Vec<u8>>,
    /// Percorso assoluto e canale.
    pub(crate) folders: Vec<(Vec<u8>, Channel)>,
    pub(crate) directory: Vec<u8>,
    /// File aperti da un altro programma per Linux, con il loro numero.
    pub(crate) inherited: Vec<Inherited>,
    /// Stato del programma, se questo processo è la copia di un altro. Vedere `Linux::fork`.
    pub(crate) state: Vec<u8>,
    /// Servizio di rete, se il programma può usarlo.
    pub(crate) network: Option<Network>,
    /// Servizio audio, se il computer lo ha.
    pub(crate) audio: Option<Audio>,
    /// Servizio grafico, se il programma può aprire finestre.
    pub(crate) display: Option<Door>,
    /// Terminale, se il programma ne ha uno.
    pub(crate) terminal: Option<Channel>,
    /// Memoria condivisa con chi ha avviato il programma, vedere [`SHARED_SERVICE`].
    pub(crate) shared: Option<SharedMemory>,
    /// Finestra con cui l'utente sceglie un file, se questo processo deve solo attenderla. Vedere `dialogs`.
    pub(crate) chooser: Option<Channel>,
    /// Vedere `Link::receive`.
    pub(crate) signals: Vec<Handle>,
    /// Ingresso, uscita ed errori.
    pub(crate) streams: [Source; 3],
}

impl Environment {
    /// `None` se i dati non seguono il protocollo.
    pub(crate) fn receive(channel: &Channel) -> Option<Self> {
        let mut environment = Self {
            arguments: Vec::new(),
            variables: Vec::new(),
            folders: Vec::new(),
            directory: b"/".to_vec(),
            inherited: Vec::new(),
            state: Vec::new(),
            signals: Vec::new(),
            network: None,
            audio: None,
            display: None,
            terminal: None,
            shared: None,
            chooser: None,
            streams: [const { Source::Null }; 3],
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
            let streams = &mut environment.streams;
            match kind {
                Kind::Argument => environment.arguments.push(data),
                Kind::Variable => environment.variables.push(data),
                Kind::Folder => environment.folders.push((data, Channel(handle?))),
                Kind::Input => streams[0] = Source::Reader(Reader(handle?)),
                Kind::Output => streams[1] = Source::Writer(Writer(handle?)),
                Kind::Error => streams[2] = Source::Writer(Writer(handle?)),
                Kind::End => return Some(environment),
                Kind::Directory => environment.directory = data,
                Kind::State => environment.state = data,
                Kind::Signals => environment.signals.push(handle?),
                Kind::File => environment.inherited.push((data, handle)),
                Kind::Service if data == SERVICE.as_bytes() => {
                    environment.network = Some(Network(Channel(handle?)));
                }
                Kind::Service if data == nova_audio_client::SERVICE.as_bytes() => {
                    environment.audio = Some(Audio(Channel(handle?)));
                }
                Kind::Service if data == nova_display_client::SERVICE.as_bytes() => {
                    environment.display = Some(Door(Channel(handle?)));
                }
                Kind::Service if data == nova_terminal_client::SERVICE.as_bytes() => {
                    environment.terminal = Some(Channel(handle?));
                }
                Kind::Service if data == SHARED_SERVICE.as_bytes() => {
                    environment.shared = Some(SharedMemory(handle?));
                }
                Kind::Service if data == nova_file_choice::SERVICE.as_bytes() => {
                    environment.chooser = Some(Channel(handle?));
                }
                // Il programma non saprebbe usare gli altri servizi di NOVA OS.
                Kind::Part | Kind::Service => {}
            }
        }
    }
}
