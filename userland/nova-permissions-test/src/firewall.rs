//! Regole del firewall e reti pubbliche o private, provate con un canale di rete come quello di
//! un'applicazione.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::thread;
use std::time::Duration;

use nova_identity_client::{Identity, Reply as Login, Request as Ask};
use nova_net_client::{
    Access, Application, Error as NetworkError, Network, Refusal as Denial, Stream,
};
use nova_permissions_client::firewall::{Place, Router, Rule};
use nova_permissions_client::{Error, Permissions, Profile, Refusal, Reply, Request};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Indirizzo con cui il router simula un computer su Internet: un'eco alla porta 7, e alla porta 9 un servizio che
/// si collega a sua volta.
const PUBLIC: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1));
const ECHO: SocketAddr = SocketAddr::new(PUBLIC, 7);
const BRIDGE: SocketAddr = SocketAddr::new(PUBLIC, 9);
/// Scheda del router simulato, in network/nova-net-simulator.
const ROUTER: Router = Router([2, 0, 0, 0, 0, 1]);
const LISTENING: u16 = 8090;
/// Resta anche dopo la prova. Nessun altro usa questi indirizzi.
const PERMANENT: &str = "* uscita * * 203.0.113.0/24 *";

struct Firewall<'a> {
    session: &'a Permissions,
    administration: Permissions,
}

impl Firewall<'_> {
    fn add(&self, rule: &str, is_permanent: bool) -> Result<(), Error> {
        let rule = Rule::parse(rule).unwrap();
        let request = Request::AddRule { rule, is_permanent };
        self.administration.perform(&request, TIMEOUT)
    }

    fn remove(&self, rule: &str) {
        let request = Request::RemoveRule(Rule::parse(rule).unwrap());
        self.administration.perform(&request, TIMEOUT).unwrap();
    }

    fn set_place(&self, place: Place) {
        let request = Request::SetPlace(ROUTER, place);
        self.administration.perform(&request, TIMEOUT).unwrap();
    }

    /// Anche una sessione senza diritti di amministrazione vede le regole.
    fn rules(&self) -> Vec<(String, bool)> {
        let mut rules = Vec::new();
        for index in 0.. {
            match self.session.ask(&Request::GetRule(index), TIMEOUT) {
                Ok((Reply::Rule(rule, is_permanent), _)) => {
                    rules.push((rule.to_string(), is_permanent));
                }
                Err(Error::Refused(Refusal::NotFound)) => break,
                other => panic!("risposta inattesa: {other:?}"),
            }
        }
        rules
    }
}

/// Apre un canale di amministrazione, dopo aver ripetuto la password.
fn administer(identity: &Identity, session: &Permissions, password: &str) -> Permissions {
    let request = Ask::Administer { password };
    let (_, administration) = identity.ask(&request, TIMEOUT).unwrap();
    let administration = administration.unwrap();
    let ticket = |request| match administration.ask(&request, TIMEOUT).unwrap() {
        (Login::Ticket(ticket), _) => ticket.0,
        answer => panic!("risposta inattesa: {answer:?}"),
    };
    let redeem = |ticket| session.ask(&Request::Administer(ticket), TIMEOUT);
    // Un biglietto rilasciato per altro, o già usato, non vale.
    let denied = Error::Refused(Refusal::Denied);
    let other = redeem(ticket(Ask::AuthorizeInstallation));
    assert_eq!(other.unwrap_err(), denied);
    let ticket = ticket(Ask::AuthorizeFirewall);
    let (reply, channel) = redeem(ticket).unwrap();
    assert_eq!(reply, Reply::Administration);
    assert_eq!(redeem(ticket).unwrap_err(), denied);
    channel.unwrap()
}

/// Attende che il servizio di rete abbia letto le regole, che riceve subito dopo la modifica.
#[track_caller]
fn wait_until(mut condition: impl FnMut() -> bool) {
    let end = nova_rt::now() + Duration::from_secs(20);
    while !condition() {
        assert!(nova_rt::now() < end, "regola mai applicata");
        thread::sleep(Duration::from_millis(5));
    }
}

fn echo(stream: &mut Stream) -> Result<(), NetworkError> {
    let mut data = [0; 4];
    stream.send(b"ecco", TIMEOUT)?;
    let count = stream.receive(&mut data, TIMEOUT)?;
    // Una connessione interrotta può anche sembrare conclusa.
    if count == 0 {
        return Err(NetworkError::Refused(Denial::Denied));
    }
    assert_eq!(data, *b"ecco");
    Ok(())
}

/// Chiede al router di collegarsi a questo computer. Vero se la connessione arriva a chi ascolta.
fn is_reachable(application: &Network, listener: &nova_net_client::Listener) -> bool {
    let mut request = application.connect(BRIDGE, TIMEOUT).unwrap();
    request.send(&LISTENING.to_le_bytes(), TIMEOUT).unwrap();
    // Se viene rifiutata il router chiude anche la richiesta.
    let refused = |request: &mut Stream| {
        let received = request.receive(&mut [0; 1], Some(Duration::from_millis(5)));
        !matches!(received, Err(NetworkError::TimedOut))
    };
    loop {
        if listener.accept(Some(Duration::from_millis(5))).is_ok() {
            return true;
        }
        if refused(&mut request) {
            return false;
        }
    }
}

/// Alla fine la rete è privata, e le applicazioni con il permesso si possono raggiungere.
pub(crate) fn check(identity: &Identity, session: &Permissions, network: &Network, password: &str) {
    let rule = "standard/editor uscita pubblica tcp 198.51.100.1/32 7-7";
    let request = Request::AddRule {
        rule: Rule::parse(rule).unwrap(),
        is_permanent: true,
    };
    let denied = Error::Refused(Refusal::Denied);
    assert_eq!(session.perform(&request, TIMEOUT), Err(denied));
    let firewall = Firewall {
        session,
        administration: administer(identity, session, password),
    };
    let share = |name| {
        let application = Application {
            profile: Profile::Standard as u8,
            name,
        };
        network.share_application(Access::ALL, application).unwrap()
    };
    let (editor, other) = (share("editor"), share("altro"));
    wait_until(|| editor.status().unwrap().router_card == Some(ROUTER.0));

    // In una rete pubblica le applicazioni non si raggiungono, nemmeno con il permesso.
    let local = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), LISTENING);
    let listener = editor.listen(local).unwrap();
    assert!(!is_reachable(&editor, &listener), "rete pubblica");
    let mut stream = editor.connect(ECHO, TIMEOUT).unwrap();
    echo(&mut stream).unwrap();
    let mut others = other.connect(ECHO, TIMEOUT).unwrap();

    // Una regola vale subito, anche per le connessioni già aperte, ma non per le altre applicazioni.
    firewall.add(rule, false).unwrap();
    assert_eq!(
        firewall.add(rule, false),
        Err(Error::Refused(Refusal::Covered))
    );
    let refused = NetworkError::Refused(Denial::Denied);
    wait_until(|| editor.connect(ECHO, TIMEOUT).err() == Some(refused));
    assert!(echo(&mut stream).is_err(), "connessione ancora aperta");
    echo(&mut others).unwrap();
    drop(editor.connect(BRIDGE, TIMEOUT).unwrap());
    // Chi riceve il canale da un'applicazione ne segue le regole, qualunque nome dichiari.
    let application = Application {
        profile: Profile::System as u8,
        name: "altro",
    };
    let helper = editor.share_application(Access::ALL, application).unwrap();
    assert_eq!(helper.connect(ECHO, TIMEOUT).err(), Some(refused));
    let helper = editor.share(Access::ALL).unwrap();
    assert_eq!(helper.connect(ECHO, TIMEOUT).err(), Some(refused));

    // La stessa regola non riguarda una rete privata.
    firewall.set_place(Place::Private);
    wait_until(|| editor.connect(ECHO, TIMEOUT).is_ok());
    assert!(is_reachable(&editor, &listener), "rete privata");
    firewall.remove(rule);

    // Una regola per tutti riguarda anche le parti del sistema.
    let everyone = "* uscita * tcp * 7-7";
    firewall.add(everyone, false).unwrap();
    wait_until(|| network.connect(ECHO, TIMEOUT).err() == Some(refused));
    firewall.remove(everyone);
    wait_until(|| network.connect(ECHO, TIMEOUT).is_ok());

    firewall.add(PERMANENT, true).unwrap();
    assert_eq!(firewall.rules(), [(PERMANENT.to_owned(), true)]);
    let first = session.ask(&Request::GetNetwork(0), TIMEOUT).unwrap().0;
    assert_eq!(first, Reply::Network(ROUTER));
    println!("Firewall provato");
}
