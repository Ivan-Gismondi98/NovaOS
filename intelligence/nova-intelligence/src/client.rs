//! Avvio del servizio e richieste, per chi mostra la finestra.

use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use nova_intelligence_protocol::{MAX_LENGTH, PROTOCOL, Reply, Request, SERVICE};
use nova_rt::ipc::{Channel, Message};

use crate::system::{ENGINE_FOLDER, FOLDER};

/// Il programma sul disco. Il supporto di installazione non l'ha.
const PROGRAM: &str = "/programmi/intelligenza/servizio";
/// Limite, compreso il modello.
const MEMORY: u64 = 32 << 30;
/// Le risposte non attendono mai il modello.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Avvia il servizio, che conserva le scelte dell'utente in `data` e finisce quando il canale si chiude.
pub fn start(data: &Path) -> io::Result<(Child, Intelligence)> {
    fs::create_dir_all(data)?;
    let [near, far] = Channel::pair().map_err(|_| io::ErrorKind::OutOfMemory)?;
    let mut command = Command::new(PROGRAM);
    command
        .env_clear()
        .stdin(Stdio::null())
        .folder(FOLDER, data, true)
        .folder(ENGINE_FOLDER, ENGINE_FOLDER, false)
        .share_memory(MEMORY);
    let installed = nova_launcher::INSTALLED;
    if Path::new(installed).is_dir() {
        command.folder(installed, installed, false);
    }
    // Il canale passa al comando.
    command.service(SERVICE, ManuallyDrop::new(far).0.raw());
    Ok((command.spawn()?, Intelligence(near)))
}

/// Canale verso il servizio.
#[derive(Debug)]
pub struct Intelligence(pub Channel);

impl Intelligence {
    /// `None` se il servizio non c'è più.
    #[must_use]
    pub fn ask(&self, request: &Request) -> Option<Reply> {
        let (kind, data) = request.encode();
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data,
            ..Message::default()
        };
        self.0.send(&mut message, TIMEOUT).ok()?;
        let mut answer = [0; MAX_LENGTH];
        let received = self.0.receive(&mut answer, TIMEOUT).ok()?;
        if received.protocol != PROTOCOL {
            return None;
        }
        Reply::decode(received.kind, &answer[..received.length])
    }
}
