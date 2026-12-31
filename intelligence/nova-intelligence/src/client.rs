//! Avvio del servizio e richieste, per chi mostra la finestra.

use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use nova_intelligence_protocol::{CONNECT, Client, MAX_LENGTH, PROTOCOL, Reply, Request, SERVICE};
use nova_rt::ipc::{Channel, Message};

use crate::system::{DOCUMENTS, ENGINE_FOLDER, FOLDER};

/// Il programma sul disco. Il supporto di installazione non l'ha.
const PROGRAM: &str = "/programmi/intelligenza/servizio";
/// Limite, compreso il modello.
const MEMORY: u64 = 32 << 30;
/// Le risposte non attendono mai il modello.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Il servizio avviato.
#[derive(Debug)]
pub struct Started {
    pub child: Child,
    pub hub: Hub,
    /// Da qui il servizio chiede le misure del computer.
    pub requests: Channel,
}

/// Con cui si aggiungono le finestre. Quando si elimina il servizio finisce, e con lui il modello.
#[derive(Debug)]
pub struct Hub(Channel);

impl Hub {
    /// Il canale da consegnare a una nuova finestra.
    pub fn open(&self, client: Client) -> io::Result<Intelligence> {
        let [near, far] = pair()?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: CONNECT,
            data: &[client as u8],
            ..Message::default()
        };
        message.handles[0] = Some(far.0);
        let sent = self.0.send(&mut message, TIMEOUT);
        sent.map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(Intelligence(near))
    }
}

fn pair() -> io::Result<[Channel; 2]> {
    Channel::pair().map_err(|_| io::ErrorKind::OutOfMemory.into())
}

/// Avvia il servizio, che conserva le scelte dell'utente in `data` e può leggere `documents`.
pub fn start(data: &Path, documents: &Path) -> io::Result<Started> {
    fs::create_dir_all(documents)?;
    fs::create_dir_all(data)?;
    let [near, far] = pair()?;
    let [requests, manager] = pair()?;
    let mut command = Command::new(PROGRAM);
    command
        .env_clear()
        .stdin(Stdio::null())
        .folder(FOLDER, data, true)
        .folder(ENGINE_FOLDER, ENGINE_FOLDER, false)
        .folder(DOCUMENTS, documents, false)
        .share_memory(MEMORY);
    // Modelli, e nomi delle applicazioni aperte.
    for folder in [nova_launcher::SYSTEM, nova_launcher::INSTALLED] {
        if Path::new(folder).is_dir() {
            command.folder(folder, folder, false);
        }
    }
    for (name, channel) in [(SERVICE, far), (nova_app_client::SERVICE, manager)] {
        // Il canale passa al comando.
        command.service(name, ManuallyDrop::new(channel).0.raw());
    }
    Ok(Started {
        child: command.spawn()?,
        hub: Hub(near),
        requests,
    })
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
