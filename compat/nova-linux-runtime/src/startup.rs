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
use nova_rt::process::Program;

use crate::consoles;
use crate::files::Source;
use crate::link::Carried;
use crate::processes::TRANSLATOR;

pub(crate) struct Environment {
    pub(crate) arguments: Vec<Vec<u8>>,
    pub(crate) variables: Vec<Vec<u8>>,
    /// Percorso assoluto e canale.
    pub(crate) folders: Vec<(Vec<u8>, Channel)>,
    pub(crate) directory: Vec<u8>,
    /// File aperti da un altro programma per Linux, vedere `Files::inheritance`.
    pub(crate) inherited: Vec<Carried>,
    /// Stato del programma, se questo processo è la copia di un altro. Vedere `Linux::fork`.
    pub(crate) state: Vec<u64>,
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
    /// Terminale di cui questo processo deve solo occuparsi. Vedere `consoles`.
    pub(crate) console: Option<Channel>,
    /// Il programma da eseguire nei processi che questo avvierà.
    pub(crate) translator: Option<Program>,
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
            console: None,
            translator: None,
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
                Kind::State => {
                    let words = data.as_chunks().0.iter();
                    environment.state = words.map(|word| u64::from_le_bytes(*word)).collect();
                }
                Kind::Signals => environment.signals.push(handle?),
                // Senza una descrizione è un altro handle dello stesso file.
                Kind::File if data.is_empty() => {
                    (environment.inherited.last_mut()?.handles).push(handle?);
                }
                Kind::File => environment.inherited.push(Carried {
                    data,
                    handles: handle.into_iter().collect(),
                }),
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
                Kind::Service if data == consoles::SERVICE.as_bytes() => {
                    environment.console = Some(Channel(handle?));
                }
                Kind::Service if data == TRANSLATOR.as_bytes() => {
                    environment.translator = Some(Program(handle?));
                }
                // Il programma non saprebbe usare gli altri servizi di NOVA OS.
                Kind::Part | Kind::Service => {}
            }
        }
    }
}
