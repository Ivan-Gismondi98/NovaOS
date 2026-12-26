//! Parte che usa i servizi di NOVA OS.

use std::collections::VecDeque;
use std::io;
use std::mem::{self, ManuallyDrop};
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus};
use std::time::Duration;

use nova_app_manifest::Platform;
use nova_app_protocol::{Ended, MAX_LENGTH, Outcome, PROTOCOL, Refusal, Reply, Request, SERVICE};
use nova_audio_client::Audio;
use nova_display_client::{Door, Program};
use nova_launcher::{Application, OpenError};
use nova_net_client::Network;
use nova_permissions_client::{
    Error as PermissionError, Permissions, Refusal as PermissionRefusal, Request as Permission,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_secrets_client::Secrets;
use nova_system_sounds_client::SystemSounds;

use crate::display::{Display, Entrance};

/// Cartella personale dell'utente.
const HOME: &str = "/dati";
/// Nome della scrivania per l'utente.
const DESKTOP_NAME: &str = "Scrivania";
/// Applicazioni avviate nello stesso momento.
const MAX_RUNNING: usize = 30;
// Si attendono insieme, per ognuna, la sua fine e il suo ingresso, più la scrivania con i suoi due canali.
const _: () = assert!(2 * MAX_RUNNING + 3 <= nova_rt::MAX_WAIT);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Attesa prima di riprovare a scrivere alla scrivania, se non legge i messaggi.
const RETRY: Option<Duration> = Some(Duration::from_millis(100));

/// Canali dell'utente che la scrivania non riceve.
pub struct Channels {
    pub permissions: Permissions,
    pub secrets: Secrets,
    /// Assenti se il computer non ha una scheda adatta.
    pub network: Option<Network>,
    pub audio: Option<Audio>,
    /// Assente se il servizio non funziona.
    pub sounds: Option<SystemSounds>,
    /// Ingresso al servizio grafico. Anche la scrivania ne riceve uno, per le proprie finestre.
    pub display: Option<Door>,
}

struct Running {
    id: u32,
    name: String,
    child: Child,
    display: Option<Entrance>,
}

struct Manager {
    channels: Channels,
    /// Assente se la scrivania ha chiuso il canale.
    desktop: Option<Channel>,
    display: Option<Display>,
    /// Ingresso della scrivania.
    entrance: Option<Entrance>,
    /// In ordine di avvio.
    running: Vec<Running>,
    last_id: u32,
    /// Da comunicare alla scrivania.
    ended: VecDeque<Ended>,
}

/// Avvia la scrivania, a cui consegna i canali `services`, e ne esegue le richieste finché non finisce.
/// Allora ferma le applicazioni e ne restituisce l'esito.
pub fn run(
    desktop: &Path,
    mut channels: Channels,
    mut services: Vec<(&str, Channel)>,
) -> io::Result<ExitStatus> {
    let [near, far] = Channel::pair().map_err(|_| io::ErrorKind::OutOfMemory)?;
    let display = channels.display.take().map(Display::new);
    let (entrance, channel) = open_entrance(display.as_ref(), Program::new(DESKTOP_NAME));
    let has_display = channel.is_some();
    services.extend(channel.map(|channel| (nova_display_client::SERVICE, channel)));
    let mut command = Command::new(desktop);
    command
        .folder(HOME, HOME, true)
        .folder("/programmi", "/programmi", false);
    if has_display {
        command.max_memory(nova_launcher::DISPLAY_MEMORY);
    }
    for (name, channel) in services.into_iter().chain([(SERVICE, far)]) {
        command.service(name, channel.0.raw());
        // Ora appartiene al comando.
        mem::forget(channel);
    }
    let mut desktop = command.spawn()?;
    drop(command);
    let mut manager = Manager {
        channels,
        desktop: Some(near),
        display,
        entrance,
        running: Vec::new(),
        last_id: 0,
        ended: VecDeque::new(),
    };
    loop {
        manager.wait(&desktop)?;
        manager.collect()?;
        manager.notify();
        if let Some(status) = desktop.try_wait()? {
            manager.stop_all();
            return Ok(status);
        }
        manager.answer();
        manager.answer_entrances();
    }
}

/// Ingresso per un programma, e la parte da consegnargli. Mancano entrambi se non ci sono schermi.
fn open_entrance(
    display: Option<&Display>,
    program: Program,
) -> (Option<Entrance>, Option<Channel>) {
    display.and_then(|_| Entrance::new(program)).unzip()
}

/// Su NOVA OS l'identificativo di un processo è il numero del suo handle, che resta del processo.
fn handle(child: &Child) -> io::Result<ManuallyDrop<Handle>> {
    let handle = Handle::from_raw(child.id().into());
    handle
        .map(ManuallyDrop::new)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

impl Manager {
    /// Attende una richiesta, o la fine di un programma.
    fn wait(&self, desktop: &Child) -> io::Result<()> {
        let mut children = vec![handle(desktop)?];
        for running in &self.running {
            children.push(handle(&running.child)?);
        }
        let mut handles: Vec<&Handle> = children.iter().map(|handle| &**handle).collect();
        handles.extend(self.desktop.iter().map(|channel| &channel.0));
        let displays = self.running.iter().map(|running| &running.display);
        let displays = displays.chain([&self.entrance]).flatten();
        handles.extend(displays.map(Entrance::handle));
        let timeout = if self.ended.is_empty() { None } else { RETRY };
        match wait(&handles, timeout) {
            Ok(_) | Err(CallError::TimedOut) => Ok(()),
            Err(error) => Err(io::Error::other(format!("attesa fallita: {error:?}"))),
        }
    }

    /// Toglie le applicazioni finite.
    fn collect(&mut self) -> io::Result<()> {
        let mut index = 0;
        while index < self.running.len() {
            let Some(status) = self.running[index].child.try_wait()? else {
                index += 1;
                continue;
            };
            let Running { id, .. } = self.running.remove(index);
            let outcome = status.code().map_or(Outcome::Interrupted, Outcome::Exited);
            self.ended.push_back(Ended { id, outcome });
        }
        Ok(())
    }

    fn notify(&mut self) {
        while let (Some(desktop), Some(ended)) = (&self.desktop, self.ended.front()) {
            match send(desktop, Ended::KIND, &ended.encode()) {
                Ok(()) => drop(self.ended.pop_front()),
                Err(CallError::TimedOut) => return,
                Err(_) => self.desktop = None,
            }
        }
        if self.desktop.is_none() {
            self.ended.clear();
        }
    }

    /// Apre il servizio grafico ai programmi che lo chiedono.
    fn answer_entrances(&mut self) {
        let Some(display) = &mut self.display else {
            return;
        };
        let applications = self.running.iter_mut().map(|running| &mut running.display);
        for entrance in applications.chain([&mut self.entrance]) {
            entrance.take_if(|entrance| !entrance.answer(display));
        }
    }

    fn stop_all(&mut self) {
        for running in &mut self.running {
            // Può essere già finita.
            let _ = running.child.kill();
            let _ = running.child.wait();
        }
    }

    /// Esegue al massimo una richiesta.
    fn answer(&mut self) {
        let mut data = [0; MAX_LENGTH];
        let received = match &self.desktop {
            Some(desktop) => desktop.receive(&mut data, NOW),
            None => return,
        };
        let request = match received {
            Ok(received) if received.protocol == PROTOCOL => {
                Request::decode(received.kind, &data[..received.length])
            }
            Err(CallError::TimedOut) => return,
            _ => {
                self.desktop = None;
                return;
            }
        };
        let result = request.map_or(Err(Refusal::Request), |request| self.execute(request));
        let reply = result.unwrap_or_else(Reply::Refused);
        let mut data = [0; MAX_LENGTH];
        // Ogni nome accettato rispetta i limiti.
        let (kind, length) = reply.encode(&mut data).unwrap_or_default();
        if let Some(desktop) = &self.desktop
            && send(desktop, kind, &data[..length]).is_err()
        {
            self.desktop = None;
        }
    }

    fn execute(&mut self, request: Request<'_>) -> Result<Reply, Refusal> {
        match request {
            Request::Evaluate(name) => {
                let application = Application::installed(name).map_err(open_error)?;
                let evaluation = self.channels.permissions.evaluate(
                    application.identity(),
                    application.manifest.declared(),
                    TIMEOUT,
                );
                evaluation.map(Reply::Evaluation).map_err(permission_error)
            }
            Request::Choose {
                name,
                resource,
                is_allowed,
                is_permanent,
            } => {
                let application = Application::installed(name).map_err(open_error)?;
                if !application.manifest.declared().contains(resource) {
                    return Err(Refusal::Forbidden);
                }
                let request = Permission::Choose {
                    application: application.identity(),
                    resource,
                    is_allowed,
                    is_permanent,
                };
                let result = self.channels.permissions.perform(&request, TIMEOUT);
                result.map(|()| Reply::Done).map_err(permission_error)
            }
            Request::Launch(name) => self.launch(name).map(Reply::Started),
            Request::GetRunning(index) => {
                let running = self.running.get(index as usize).ok_or(Refusal::NotFound)?;
                Ok(Reply::Running {
                    id: running.id,
                    name: running.name.clone(),
                })
            }
            Request::Stop(id) => {
                let mut running = self.running.iter_mut();
                let running = running.find(|running| running.id == id);
                let child = &mut running.ok_or(Refusal::NotFound)?.child;
                child.kill().map_err(|_| Refusal::Unavailable)?;
                Ok(Reply::Done)
            }
        }
    }

    fn launch(&mut self, name: &str) -> Result<u32, Refusal> {
        if self.running.len() >= MAX_RUNNING {
            return Err(Refusal::Limit);
        }
        let application = Application::installed(name).map_err(open_error)?;
        let is_linux = application.manifest.platform == Platform::Linux;
        if is_linux && !nova_launcher::supports_linux() {
            return Err(Refusal::Compatibility);
        }
        let Channels {
            permissions,
            secrets,
            network,
            audio,
            sounds,
            ..
        } = &self.channels;
        let identity = application.identity();
        let evaluation = permissions.evaluate(identity, application.manifest.declared(), TIMEOUT);
        let allowed = evaluation.map_err(permission_error)?.allowed;
        let request = nova_secrets_client::Request::ShareApplication(identity);
        // Senza segreti o senza audio un'applicazione può comunque funzionare.
        let secrets = secrets.share(&request, TIMEOUT).ok();
        let access = nova_launcher::audio_access(allowed);
        let audio = audio.as_ref().and_then(|audio| audio.share(access).ok());
        let program = nova_launcher::display_access(&application, allowed);
        let (display, channel) = open_entrance(self.display.as_ref(), program);
        let command = nova_launcher::command(
            &application,
            Path::new(HOME),
            allowed,
            secrets,
            network.as_ref(),
            audio.map(|(audio, _)| audio),
            sounds.as_ref(),
            channel,
        );
        let child = command.and_then(|mut command| command.spawn());
        let child = child.map_err(|error| {
            eprintln!("{name} non avviata: {error}");
            Refusal::Unavailable
        })?;
        self.last_id += 1;
        self.running.push(Running {
            id: self.last_id,
            name: application.name,
            child,
            display,
        });
        Ok(self.last_id)
    }
}

fn send(channel: &Channel, kind: u32, data: &[u8]) -> Result<(), CallError> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data,
        ..Message::default()
    };
    channel.send(&mut message, NOW)
}

fn open_error(error: OpenError) -> Refusal {
    match error {
        OpenError::Name => Refusal::Request,
        OpenError::File(error) if error.kind() == io::ErrorKind::NotFound => Refusal::NotFound,
        OpenError::File(_) => Refusal::Unavailable,
        OpenError::Manifest(_) | OpenError::Mismatch | OpenError::Requirement | OpenError::Root => {
            Refusal::Application
        }
        OpenError::Signature => Refusal::Signature,
    }
}

fn permission_error(error: PermissionError) -> Refusal {
    match error {
        PermissionError::Refused(PermissionRefusal::Forbidden | PermissionRefusal::SessionOnly) => {
            Refusal::Forbidden
        }
        PermissionError::Refused(PermissionRefusal::Limit) => Refusal::Limit,
        _ => Refusal::Unavailable,
    }
}
