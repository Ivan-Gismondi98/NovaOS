//! Tre sessioni dello stesso utente: la seconda ritrova i segreti e solo le scelte permanenti, la terza i
//! segreti dopo il cambio della password.

use std::fs;
use std::os::nova::take_service;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use nova_audio_client::{Audio, WHOLE};
use nova_identity_client::{Identity, Refusal as LoginRefusal, Reply as Login, Request as Ask};
use nova_launcher::{Application, MANIFEST, PROGRAM};
use nova_net_client::Network;
use nova_permissions_client::{
    Error, Evaluation, Permissions, Profile, Refusal, Reply, Request, Resource, Resources,
};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_secrets_client::Secrets;
use nova_supervision::system::{OPEN_SESSION, PROTOCOL, SERVICE};
use nova_system_sounds_client::{
    Error as SoundError, Outcome, Refusal as SoundRefusal, SystemSounds,
};

use crate::application::{CHANGED, LETTER};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
const NAME: &str = "mario";
const FIRST: &str = "cavallo batteria graffetta";
const SECOND: &str = "pioggia sul tetto";
const THIRD: &str = "finestra sul cortile";
const HOME: &str = "/dati";
/// Lo crea la seconda sessione.
const CHANGED_PASSWORD: &str = "/dati/password-cambiata";
/// Applicazione non installata, con lo stesso nome di quella installata.
const EXTERNAL: &str = "/dati/scaricati/editor";

fn service(name: &str) -> Channel {
    let handle = take_service(name).and_then(Handle::from_raw);
    Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
}

/// Crea l'utente, poi accede finché l'ultima sessione non sceglie una password che questo programma non
/// prova.
pub(crate) fn log_in() {
    let identity = Identity(service("identita"));
    let name = NAME;
    let requests = match identity.ask(&Ask::Status, TIMEOUT) {
        Ok((Login::Answer(false), _)) => vec![Ask::SetUp {
            name,
            password: FIRST,
        }],
        _ => [FIRST, SECOND]
            .map(|password| Ask::LogIn { name, password })
            .into(),
    };
    let ticket = requests
        .iter()
        .find_map(|request| match identity.ask(request, TIMEOUT) {
            Ok((Login::Ticket(ticket), _)) => Some(ticket),
            Err(nova_identity_client::Error::Refused(LoginRefusal::Wrong)) => None,
            other => panic!("risposta inattesa: {other:?}"),
        });
    let Some(ticket) = ticket else {
        println!("Permessi provati");
        return;
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN_SESSION,
        data: &ticket.0,
        ..Message::default()
    };
    service(SERVICE).send(&mut message, TIMEOUT).unwrap();
}

fn set(resources: &[Resource]) -> Resources {
    resources.iter().copied().collect()
}

struct Session {
    permissions: Permissions,
    secrets: Secrets,
    network: Network,
    audio: Audio,
}

impl Session {
    #[track_caller]
    fn evaluate(&self, application: &Application) -> Evaluation {
        let declared = application.manifest.declared();
        let result = self
            .permissions
            .evaluate(application.identity(), declared, TIMEOUT);
        result.unwrap_or_else(|error| panic!("{error:?}"))
    }

    fn choose(
        &self,
        application: &Application,
        resource: Resource,
        is_allowed: bool,
        is_permanent: bool,
    ) -> Result<(), Error> {
        let request = Request::Choose {
            application: application.identity(),
            resource,
            is_allowed,
            is_permanent,
        };
        self.permissions.perform(&request, TIMEOUT)
    }

    /// Avvia l'applicazione con ciò che risulta concesso.
    #[track_caller]
    fn launch(&self, application: &Application, documents: &str) {
        let allowed = self.evaluate(application).allowed;
        let network = if allowed.contains(Resource::Listening) {
            "ingresso"
        } else if allowed.contains(Resource::LocalNetwork) {
            "rete"
        } else if allowed.contains(Resource::Network) {
            "internet"
        } else {
            "isolata"
        };
        let microphone = if allowed.contains(Resource::Microphone) {
            "microfono"
        } else {
            "muta"
        };
        let request = nova_secrets_client::Request::ShareApplication(application.identity());
        let secrets = self.secrets.share(&request, TIMEOUT).unwrap();
        let access = nova_launcher::audio_access(allowed);
        let (audio, number) = self.audio.share(access).unwrap();
        assert_eq!(self.audio.status(number).unwrap().access, access);
        let home = Path::new(HOME);
        let mut command = nova_launcher::command(
            application,
            home,
            allowed,
            Some(secrets),
            Some(&self.network),
            Some(audio),
            None,
        )
        .unwrap();
        let status = command
            .args(["applicazione", documents, network, microphone])
            .status()
            .unwrap();
        assert!(status.success(), "applicazione interrotta: {status}");
        let status = self.audio.status(WHOLE).unwrap();
        assert!(!status.is_recording, "microfono ancora acceso");
    }
}

pub(crate) fn run() {
    let identity = Identity(service("identita"));
    let session = Session {
        permissions: Permissions(service("permessi")),
        secrets: crate::secrets::connect(),
        network: Network(service(nova_net_client::SERVICE)),
        audio: Audio(service(nova_audio_client::SERVICE)),
    };
    let error = session.permissions.ask(&Request::CloseSession(1), TIMEOUT);
    assert_eq!(error.unwrap_err(), Error::Refused(Refusal::Denied));

    let editor = Application::installed("editor").unwrap();
    assert_eq!(editor.profile, Profile::Standard);
    let is_first = !fs::exists("/dati/documenti").unwrap();
    crate::secrets::check_session(&session.secrets, is_first);
    let change = |old, new| {
        let request = Ask::ChangePassword { old, new };
        identity.perform(&request, TIMEOUT)
    };
    if is_first {
        check_sounds();
        first(&session, &editor);
        println!("Prima sessione provata");
    } else if !fs::exists(CHANGED_PASSWORD).unwrap() {
        change(FIRST, SECOND).unwrap();
        fs::write(CHANGED_PASSWORD, "").unwrap();
        second(&session, &editor);
        crate::secrets::check_session(&session.secrets, false);
        println!("Seconda sessione provata");
    } else {
        change(SECOND, THIRD).unwrap();
        println!("Terza sessione provata");
    }
}

/// Il primo suono esce per intero: lo controlla tools/nova-dev, `sound.rs`.
fn check_sounds() {
    let sounds = SystemSounds(service(nova_system_sounds_client::SERVICE));
    let play = |id| sounds.play(id, TIMEOUT);
    let missing = Err(SoundError::Refused(SoundRefusal::NotFound));
    assert_eq!(play("rete.inventata"), missing);
    let wrong = Err(SoundError::Refused(SoundRefusal::Request));
    assert_eq!(play("../catalogo"), wrong);
    // I suoni dell'interfaccia sono spenti finché l'utente non li sceglie.
    assert_eq!(play("interfaccia.volume"), Ok(Outcome::Disabled));

    assert_eq!(play("rete.persa"), Ok(Outcome::Played));
    // Lo stesso evento non si ripete finché il suo suono non è finito.
    assert_eq!(play("rete.persa"), Ok(Outcome::Limited));
    let end = Instant::now() + Duration::from_secs(60);
    while play("rete.persa").unwrap() == Outcome::Limited {
        assert!(Instant::now() < end, "suono mai finito");
        thread::sleep(Duration::from_millis(50));
    }
    println!("Suoni di sistema provati");
}

fn first(session: &Session, editor: &Application) {
    let letter = Path::new(HOME).join(LETTER.trim_start_matches('/'));
    fs::create_dir(letter.parent().unwrap()).unwrap();
    fs::write(&letter, "scritta dall'utente\n").unwrap();

    // Nulla è concesso prima di una scelta, tranne ciò che la regola dà a tutti.
    let asked = set(&[
        Resource::Documents,
        Resource::DocumentChanges,
        Resource::Network,
        Resource::Listening,
        Resource::LocalNetwork,
        Resource::Screen,
        Resource::Microphone,
    ]);
    let evaluation = session.evaluate(editor);
    assert_eq!(evaluation.allowed, set(&[Resource::Notifications]));
    assert_eq!(evaluation.ask, asked);
    assert_eq!(evaluation.session_only, set(&[Resource::Screen]));
    session.launch(editor, "nulla");

    session
        .choose(editor, Resource::Documents, true, true)
        .unwrap();
    session
        .choose(editor, Resource::Network, true, false)
        .unwrap();
    session.launch(editor, "lettura");
    session
        .choose(editor, Resource::LocalNetwork, true, false)
        .unwrap();
    session
        .choose(editor, Resource::Microphone, true, false)
        .unwrap();
    session.launch(editor, "lettura");
    assert_eq!(fs::read(&letter).unwrap(), b"scritta dall'utente\n");
    session
        .choose(editor, Resource::DocumentChanges, true, false)
        .unwrap();
    session
        .choose(editor, Resource::Listening, true, false)
        .unwrap();
    session
        .choose(editor, Resource::LocalNetwork, false, false)
        .unwrap();
    session
        .choose(editor, Resource::Microphone, false, false)
        .unwrap();
    session.launch(editor, "modifica");
    assert_eq!(fs::read(&letter).unwrap(), CHANGED.as_bytes());
    assert_eq!(
        session.choose(editor, Resource::Screen, true, true),
        Err(Error::Refused(Refusal::SessionOnly))
    );
    session
        .choose(editor, Resource::Screen, false, true)
        .unwrap();

    // Un'applicazione scaricata non eredita nulla da quella installata con lo stesso nome.
    let directory = Path::new(EXTERNAL);
    fs::create_dir_all(directory).unwrap();
    fs::copy(
        "/programmi/applicazioni/editor/programma",
        directory.join(PROGRAM),
    )
    .unwrap();
    let manifest = "identificativo = editor\n\
                    nome = Editor\n\
                    versione = 1.0.0\n\
                    editore = Sconosciuto\n\
                    permesso = documenti: Aprire i tuoi file\n\
                    permesso = credenziali: Accedere al posto tuo\n";
    fs::write(directory.join(MANIFEST), manifest).unwrap();
    let external = Application::external(directory).unwrap();
    let evaluation = session.evaluate(&external);
    assert_eq!(evaluation.ask, set(&[Resource::Documents]));
    assert_eq!(evaluation.denied, set(&[Resource::Credentials]));
    assert!(evaluation.allowed.is_empty());
    assert_eq!(
        session.choose(&external, Resource::Credentials, true, false),
        Err(Error::Refused(Refusal::Forbidden))
    );
    session.launch(&external, "nulla");
}

fn second(session: &Session, editor: &Application) {
    let evaluation = session.evaluate(editor);
    let allowed = set(&[Resource::Documents, Resource::Notifications]);
    assert_eq!(evaluation.allowed, allowed);
    let asked = set(&[
        Resource::DocumentChanges,
        Resource::Network,
        Resource::Listening,
        Resource::LocalNetwork,
        Resource::Microphone,
    ]);
    assert_eq!(evaluation.ask, asked);
    assert_eq!(evaluation.denied, set(&[Resource::Screen]));
    session.launch(editor, "lettura");

    // L'utente vede le proprie scelte e può ritirarle.
    let mut choices = Vec::new();
    for index in 0.. {
        match session.permissions.ask(&Request::GetChoice(index), TIMEOUT) {
            Ok((Reply::Choice(saved), _)) => {
                assert!(saved.is_permanent);
                choices.push((saved.choice.resource, saved.choice.is_allowed));
            }
            Err(Error::Refused(Refusal::NotFound)) => break,
            other => panic!("risposta inattesa: {other:?}"),
        }
    }
    let expected = [(Resource::Documents, true), (Resource::Screen, false)];
    assert_eq!(choices, expected);
    let forget = Request::Forget(editor.identity(), Resource::Documents);
    session.permissions.perform(&forget, TIMEOUT).unwrap();
    session.launch(editor, "nulla");
}
