//! Avvio del servizio e richieste, per chi mostra la finestra.

use std::error::Error;
use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use nova_external_disks::ExternalDisks;
use nova_rt::ipc::{Channel, Message};

use crate::disks::DOCUMENTS;
use crate::protocol::{MAX_LENGTH, PROTOCOL, Reply, Request, SERVICE};

/// Il programma sul disco.
const PROGRAM: &str = "/programmi/riparazione-dischi";
/// Limite, che basta per un disco di alcuni TiB: l'esame tiene in memoria le mappe dell'intero volume.
const MEMORY: u64 = 512 << 20;
/// Le risposte non attendono mai il disco.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Comando che avvia il servizio, e il canale da dare alla finestra. `disks` deve permettere la riparazione, e nella
/// cartella `documents` finiscono i rapporti e i file recuperati.
///
/// Il servizio finisce quando il canale si chiude, dopo aver concluso ciò che stava scrivendo sul disco.
pub fn command(
    disks: &ExternalDisks,
    documents: &Path,
) -> Result<(Command, Repairs), Box<dyn Error>> {
    let disks = disks.share_repair();
    let disks = disks.map_err(|error| format!("dischi esterni: {error:?}"))?;
    let [near, far] = Channel::pair().map_err(|error| format!("canale: {error:?}"))?;
    let mut command = Command::new(PROGRAM);
    command
        .env_clear()
        .stdin(Stdio::null())
        .folder(DOCUMENTS, documents, true)
        .share_memory(MEMORY);
    for (name, channel) in [(nova_external_disks::SERVICE, disks.0), (SERVICE, far)] {
        // Il canale passa al comando.
        command.service(name, ManuallyDrop::new(channel).0.raw());
    }
    Ok((command, Repairs(near)))
}

/// Canale verso il servizio.
#[derive(Debug)]
pub struct Repairs(pub Channel);

impl Repairs {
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
