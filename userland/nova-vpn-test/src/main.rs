//! Programma avviato come accesso e poi come sessione, che usa la VPN come farebbe la finestra. Il server e i controlli su ciò che passa
//! sul cavo sono in `network/nova-net-simulator`, `vpn.rs`: vanno cambiati insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    match std::env::args().next().as_deref() {
        Some("accesso") => program::log_in(),
        _ => program::run(),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
    use std::os::nova::take_service;
    use std::thread::{scope, sleep};
    use std::time::{Duration, Instant};

    use nova_clock_client::{Clock, Request as ClockRequest};
    use nova_identity_client::{Identity, Reply, Request};
    use nova_rt::ipc::{Channel, Handle, Message};
    use nova_secrets_client::{Error as SecretError, Refusal, Secrets};
    use nova_supervision::system;
    use nova_vpn_client::{Door, Error, Failure, Phase, SERVICE, State, Vpn};
    use nova_vpn_protocol::PROTOCOL;

    const TIMEOUT: Duration = Duration::from_secs(20);
    /// Tempo per una risposta che non deve arrivare.
    const SHORT: Duration = Duration::from_millis(1500);
    /// Byte per misurare la velocità, che tornano indietro.
    const LENGTH: usize = 2_000_000;
    const ECHO: u16 = 7;
    const PASSWORD: &str = "una frase lunga";
    /// Computer su Internet, che si raggiunge anche senza VPN.
    const PUBLIC: Ipv4Addr = Ipv4Addr::new(198, 51, 100, 1);
    const PUBLIC_V6: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0, 3, 0, 0, 0, 1);
    /// Il server dentro la VPN.
    const SERVER: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 1);
    const SERVER_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 9, 0, 0, 0, 0, 0, 1);
    /// Porta che scollega il cavo per poco, e quella dei comandi.
    const CABLE: u16 = 10;
    const CONTROL: u16 = 11;
    /// Chiavi pubblicate nella RFC 7748, capitolo 6.1, e una chiave di un server che non c'è.
    const SERVER_KEY: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";
    const OTHER_KEY: &str = "WNGXIovhZhBuiEY4NAx+Rxo5CJPSdSC+MqB7ck4Bz0A=";
    const EVERYTHING: &str = "0.0.0.0/0, ::/0";
    const NAMED: &str = "vpn.prova:51820";

    fn configuration(networks: &str, key: &str, endpoint: &str) -> String {
        format!(
            "# Configurazione di prova\n\
             [Interface]\n\
             PrivateKey = dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=\n\
             Address = 10.9.0.2/32, fd00:9::2/128\n\
             DNS = 10.9.0.1\n\
             [Peer]\n\
             PublicKey = {key}\n\
             PresharedKey = AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=\n\
             AllowedIPs = {networks}\n\
             Endpoint = {endpoint}\n"
        )
    }

    struct Window {
        door: Door,
        vpn: Vpn,
        /// Canale di amministrazione del servizio di identità.
        administration: Identity,
    }

    impl Window {
        fn ticket(&self, request: &Request<'_>) -> [u8; 16] {
            let Ok((Reply::Ticket(ticket), _)) = self.administration.ask(request, Some(TIMEOUT))
            else {
                panic!("biglietto non ottenuto");
            };
            ticket.0
        }

        /// Conserva una configurazione, come dopo la conferma di un amministratore.
        #[track_caller]
        fn add(&self, name: &str, text: &str) -> u32 {
            self.vpn.prepare(text.as_bytes()).unwrap();
            let ticket = self.ticket(&Request::AuthorizeVpn);
            self.vpn.add(ticket, name).unwrap()
        }

        fn state(&self) -> State {
            self.vpn.state().unwrap()
        }

        /// Attende una fase, senza passare da altre che non siano tra quelle indicate.
        fn wait(&self, phase: Phase, allowed: &[Phase], limit: Duration) -> State {
            let start = Instant::now();
            loop {
                let state = self.state();
                if state.phase == phase {
                    return state;
                }
                assert!(
                    allowed.contains(&state.phase),
                    "attesa {phase:?}: {state:?}"
                );
                assert!(start.elapsed() < limit, "attesa {phase:?}: {state:?}");
                sleep(Duration::from_millis(20));
            }
        }

        fn connect(&self, id: u32) -> State {
            self.vpn.connect(id).unwrap();
            let allowed = [Phase::Searching, Phase::Connecting];
            self.wait(Phase::Connected, &allowed, TIMEOUT)
        }

        fn disconnect(&self) {
            self.vpn.disconnect().unwrap();
            assert_eq!(self.state(), State::default());
        }
    }

    fn echo_of(stream: &mut TcpStream) {
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        stream.write_all(b"prova").unwrap();
        let mut data = [0; 5];
        stream.read_exact(&mut data).unwrap();
        assert_eq!(&data, b"prova");
    }

    #[track_caller]
    fn reach(address: SocketAddr) -> TcpStream {
        let mut stream = TcpStream::connect_timeout(&address, TIMEOUT);
        let start = Instant::now();
        while let Err(error) = &stream
            && error.kind() == ErrorKind::NetworkUnreachable
            && start.elapsed() < TIMEOUT
        {
            // Il sistema può non avere ancora un indirizzo.
            sleep(Duration::from_millis(20));
            stream = TcpStream::connect_timeout(&address, TIMEOUT);
        }
        let mut stream = stream.unwrap_or_else(|error| panic!("{address}: {error}"));
        echo_of(&mut stream);
        stream
    }

    /// Nessuna connessione e nessun messaggio possono arrivare.
    #[track_caller]
    fn is_stopped(address: SocketAddr) {
        let error = TcpStream::connect_timeout(&address, SHORT).unwrap_err();
        assert!(
            matches!(
                error.kind(),
                ErrorKind::TimedOut | ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable
            ),
            "{address}: {error}"
        );
        let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
        socket.set_read_timeout(Some(SHORT)).unwrap();
        if socket.send_to(b"fermo", address).is_ok() {
            socket.recv_from(&mut [0; 8]).unwrap_err();
        }
    }

    /// Invia un comando al router e restituisce i pacchetti visibili e quelli cifrati.
    #[track_caller]
    fn command(address: Ipv4Addr, data: [u8; 2]) -> [u32; 2] {
        let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        socket.send_to(&data, (address, CONTROL)).unwrap();
        let mut answer = [0; 8];
        let received = socket.recv(&mut answer);
        assert_eq!(received.ok(), Some(answer.len()), "comando {data:?}");
        let (numbers, _) = answer.as_chunks::<4>();
        [numbers[0], numbers[1]].map(u32::from_le_bytes)
    }

    #[track_caller]
    fn watch(everything: bool) {
        command(PUBLIC, [1, everything.into()]);
    }

    /// Controlla che finora nulla sia passato fuori dalla VPN. Restituisce i messaggi cifrati.
    #[track_caller]
    fn report() -> u32 {
        let [visible, encrypted] = command(PUBLIC, [3, 0]);
        assert_eq!(visible, 0, "pacchetti passati fuori dalla VPN");
        encrypted
    }

    /// Anche la risposta si perde, se deve passare dalla VPN.
    fn silence(seconds: u8) {
        let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
        socket.send_to(&[2, seconds], (PUBLIC, CONTROL)).unwrap();
        sleep(Duration::from_millis(500));
    }

    /// Megabit al secondo, contando i dati in entrambe le direzioni.
    fn speed() -> usize {
        let mut stream = reach((PUBLIC, ECHO).into());
        let start = Instant::now();
        let mut writer = stream.try_clone().unwrap();
        scope(|scope| {
            scope.spawn(move || {
                let data = [7; 16_384];
                let mut left = LENGTH;
                while left > 0 {
                    let count = left.min(data.len());
                    writer.write_all(&data[..count]).unwrap();
                    left -= count;
                }
            });
            let mut data = [0; 16_384];
            let mut received = 0;
            while received < LENGTH {
                let count = stream.read(&mut data).unwrap();
                assert!(count > 0 && data[..count].iter().all(|byte| *byte == 7));
                received += count;
            }
        });
        2 * LENGTH * 8 / start.elapsed().as_micros().max(1) as usize
    }

    fn check_everything(window: &Window, id: u32) {
        let before = reach((PUBLIC, ECHO).into());
        let plain = speed();
        watch(true);
        let state = window.connect(id);
        assert_eq!(state.active, Some(id));
        assert!(state.is_exclusive && state.last_handshake.is_some());
        // Una connessione iniziata prima continuerebbe fuori dalla VPN.
        let mut before = before;
        before.set_read_timeout(Some(TIMEOUT)).unwrap();
        let end = before.read(&mut [0; 8]);
        assert!(!matches!(end, Ok(1..)), "{end:?}");

        for address in [
            (PUBLIC, ECHO).into(),
            (PUBLIC_V6, ECHO).into(),
            (SERVER, ECHO).into(),
            (SERVER_V6, ECHO).into(),
        ] {
            drop(reach(address));
        }
        let names = ("eco.prova", ECHO).to_socket_addrs().unwrap();
        assert!(names.count() > 0);
        let encrypted = speed();
        let state = window.state();
        assert!(state.sent as usize > LENGTH && state.received as usize > LENGTH);
        println!("VPN: {encrypted} Mbit/s, senza {plain} Mbit/s");

        // Il cavo si scollega per poco.
        let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
        socket.send_to(b"scollega", (PUBLIC, CABLE)).unwrap();
        sleep(Duration::from_secs(1));
        drop(reach((PUBLIC, ECHO).into()));
        // Una sola VPN alla volta, e quella in uso non si può eliminare.
        let refused = Err(Error::Refused(Failure::Request));
        assert_eq!(window.vpn.connect(id + 1), refused);
        assert_eq!(window.vpn.remove(id), refused);
        println!("VPN dopo il cavo scollegato: {:?}", window.state().phase);
    }

    /// Il server smette di rispondere: tutto si ferma, poi riprende da solo.
    fn check_silence(window: &Window) {
        silence(40);
        let mut has_failed = false;
        let start = Instant::now();
        while window.state().phase != Phase::Silent {
            assert!(start.elapsed() < Duration::from_secs(38));
            // Il traffico senza risposta fa capire che il server non c'è più.
            is_stopped((PUBLIC, ECHO).into());
            has_failed = true;
        }
        assert!(has_failed && window.state().phase.is_stopped());
        is_stopped((PUBLIC_V6, ECHO).into());
        println!("VPN senza risposta: traffico fermo");
        window.wait(Phase::Connected, &[Phase::Silent], Duration::from_secs(60));
        drop(reach((PUBLIC, ECHO).into()));
        println!("VPN ripresa");
    }

    /// Il servizio si interrompe: la rete resta ferma finché l'utente non decide, e nulla riparte da solo.
    fn check_fault(window: &mut Window, id: u32) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: 0xfa,
            ..Message::default()
        };
        window.vpn.0.send(&mut message, Some(TIMEOUT)).unwrap();
        window.vpn.0.receive(&mut [], Some(TIMEOUT)).unwrap_err();
        is_stopped((PUBLIC, ECHO).into());
        window.vpn = window.door.open().unwrap();
        assert_eq!(window.state().phase, Phase::Blocked);
        is_stopped((PUBLIC, ECHO).into());
        println!("VPN interrotta: traffico fermo");
        // I segreti arrivano anche al servizio nuovo.
        window.connect(id);
        drop(reach((PUBLIC, ECHO).into()));
        window.disconnect();
        println!("VPN: {} messaggi cifrati", report());
        drop(reach((PUBLIC, ECHO).into()));
    }

    /// Solo alcune reti passano dalla VPN.
    fn check_partial(window: &Window) {
        let networks = "10.9.0.0/24, fd00:9::/64";
        let text = configuration(networks, SERVER_KEY, "10.0.2.2:51820");
        let id = window.add("Parziale", &text);
        let mut before = reach((PUBLIC, ECHO).into());
        watch(false);
        assert!(!window.connect(id).is_exclusive);
        echo_of(&mut before);
        drop(reach((SERVER, ECHO).into()));
        drop(reach((SERVER_V6, ECHO).into()));
        silence(3);
        drop(reach((PUBLIC, ECHO).into()));
        is_stopped((SERVER, ECHO).into());
        window.disconnect();
        report();
        println!("VPN parziale provata");
    }

    fn check_errors(window: &Window) {
        let refused = Err(Error::Refused(Failure::Request));
        assert_eq!(window.state(), State::default());
        let absent = Err(Error::Refused(Failure::NotFound));
        assert_eq!(window.vpn.connect(1), absent);
        assert_eq!(
            window.vpn.prepare(b"[Interface]\nMTU=x\n"),
            Err(Error::Invalid(Some(2)))
        );
        assert_eq!(window.vpn.prepare(b""), Err(Error::Invalid(None)));

        let missing = configuration(EVERYTHING, SERVER_KEY, "nessuno.prova:51820");
        let missing = window.add("Senza server", &missing);
        window.vpn.connect(missing).unwrap();
        let state = window.wait(Phase::Idle, &[Phase::Searching], TIMEOUT);
        assert_eq!(state.active, Some(missing));
        assert_eq!(state.failure, Some(Failure::ServerName));
        drop(reach((PUBLIC, ECHO).into()));

        // Il server non risponde a chi usa una chiave sbagliata, e la rete resta ferma.
        let wrong = configuration(EVERYTHING, OTHER_KEY, NAMED);
        let wrong = window.add("Chiave sbagliata", &wrong);
        watch(true);
        window.vpn.connect(wrong).unwrap();
        window.wait(Phase::Connecting, &[Phase::Searching], TIMEOUT);
        assert_eq!(window.vpn.connect(missing), refused);
        is_stopped((PUBLIC, ECHO).into());
        assert_eq!(window.state().phase, Phase::Connecting);
        window.disconnect();
        report();
        drop(reach((PUBLIC, ECHO).into()));
        for id in [missing, wrong] {
            window.vpn.remove(id).unwrap();
            assert_eq!(window.vpn.remove(id), absent);
        }
        assert_eq!(window.vpn.entry(0), Ok(None));
        println!("VPN: errori provati");
    }

    /// Nulla si conserva senza un amministratore, e le chiavi non si possono più leggere.
    fn check_confirmation(window: &Window) {
        let text = configuration(EVERYTHING, SERVER_KEY, NAMED);
        let refused = |failure| Err(Error::Refused(failure));
        let ticket = || window.ticket(&Request::AuthorizeVpn);
        assert_eq!(window.vpn.add(ticket(), "Casa"), refused(Failure::Request));

        let file = format!("{text}PersistentKeepalive = 25\n[Interface]\n");
        assert!(matches!(
            window.vpn.prepare(file.as_bytes()),
            Err(Error::Invalid(Some(_)))
        ));
        let file = text.replacen("[Interface]", "[Interface]\nPostUp = comando", 1);
        let file = format!("{file}PersistentKeepalive = 25\n");
        let shown = window.vpn.prepare(file.as_bytes()).unwrap();
        assert_eq!(shown.server, NAMED);
        assert_eq!(shown.addresses, ["10.9.0.2/32", "fd00:9::2/128"]);
        assert_eq!(shown.networks, ["0.0.0.0/0", "::/0"]);
        assert_eq!(shown.name_servers, ["10.9.0.1"]);
        assert_eq!(shown.ignored, ["PostUp"]);
        assert!(shown.is_exclusive && shown.keepalive == Some(25));

        // Un biglietto inventato, uno per un'altra operazione e uno già usato non valgono.
        let other = window.ticket(&Request::AuthorizeClock);
        for wrong in [[7; 16], other] {
            assert_eq!(window.vpn.add(wrong, "Casa"), refused(Failure::Denied));
        }
        assert_eq!(window.vpn.add(ticket(), " Casa"), refused(Failure::Name));
        // La conferma vale solo per il programma che ha mostrato il riassunto.
        let second = window.door.open().unwrap();
        assert_eq!(second.add(ticket(), "Casa"), refused(Failure::Request));
        let used = ticket();
        let id = window.vpn.add(used, "Casa").unwrap();
        assert_eq!(window.vpn.add(used, "Altra"), refused(Failure::Request));
        assert_eq!(second.describe(id).unwrap(), shown);
        window.vpn.prepare(text.as_bytes()).unwrap();
        assert_eq!(window.vpn.add(used, "Altra"), refused(Failure::Denied));
        assert_eq!(window.vpn.add(ticket(), "Casa"), refused(Failure::Name));

        // Una configurazione lunga occupa più segreti.
        let networks: Vec<_> = (0..200).map(|index| format!("10.1.{index}.0/24")).collect();
        let long = configuration(&networks.join(","), SERVER_KEY, NAMED);
        let long = window.add("Lunga", &long);
        assert_eq!(window.vpn.describe(long).unwrap().networks, networks);
        assert_eq!(window.vpn.entry(1).unwrap().unwrap().name, "Lunga");
        for id in [id, long] {
            window.vpn.remove(id).unwrap();
        }
        let absent = Err(Error::Refused(Failure::NotFound));
        assert_eq!(window.vpn.describe(id), absent);

        // Una troppo lunga non lascia nulla.
        let networks: Vec<_> = (0..1000)
            .map(|index| format!("2001:db8:1111:2222:3333:4444:5555:{index:x}/128"))
            .collect();
        let huge = configuration(&networks.join(","), SERVER_KEY, NAMED);
        window.vpn.prepare(huge.as_bytes()).unwrap();
        assert_eq!(window.vpn.add(ticket(), "Enorme"), refused(Failure::Limit));
        assert_eq!(window.vpn.entry(0), Ok(None));

        // La sessione ha i propri segreti, ma non quelli della VPN.
        let id = window.add("Casa", &text);
        let secrets = Secrets(service(nova_secrets_client::SERVICE));
        assert_eq!(
            secrets.name(0, Some(TIMEOUT)),
            Err(SecretError::Refused(Refusal::NotFound))
        );
        window.vpn.remove(id).unwrap();
        println!("VPN: conferme provate");
    }

    /// Il server rifiuta le richieste meno recenti dell'ultima: l'orologio indietro di un giorno non deve impedire il
    /// collegamento.
    fn check_clock(window: &Window, id: u32) {
        let clock = Clock(service(nova_clock_client::SERVICE));
        let ticket = window.ticket(&Request::AuthorizeClock);
        let clock = clock.administer(ticket, Some(TIMEOUT)).unwrap();
        let date = nova_rt::date().unwrap() - Duration::from_secs(86_400);
        let request = ClockRequest::SetDate(date.as_secs());
        clock.perform(&request, Some(TIMEOUT)).unwrap();
        assert!(nova_rt::date().unwrap() < date + TIMEOUT);
        window.connect(id);
        window.disconnect();
        println!("VPN con l'orologio indietro");
    }

    fn service(name: &str) -> Channel {
        let channel = take_service(name).and_then(Handle::from_raw);
        Channel(channel.unwrap_or_else(|| panic!("servizio {name} assente")))
    }

    /// Crea l'amministratore ed entra. La seconda volta la prova è finita.
    pub(super) fn log_in() {
        let identity = Identity(service(nova_identity_protocol::SERVICE));
        let timeout = Some(TIMEOUT);
        let Ok((Reply::Answer(false), _)) = identity.ask(&Request::Status, timeout) else {
            return;
        };
        let request = Request::SetUp {
            name: "ada",
            password: PASSWORD,
        };
        let Ok((Reply::Ticket(ticket), _)) = identity.ask(&request, timeout) else {
            panic!("utente non creato");
        };
        let mut message = Message {
            protocol: system::PROTOCOL,
            kind: system::OPEN_SESSION,
            data: &ticket.0,
            ..Message::default()
        };
        service(system::SERVICE)
            .send(&mut message, timeout)
            .unwrap();
    }

    pub(super) fn run() {
        let door = Door(service(SERVICE));
        let vpn = door.open().unwrap();
        let identity = Identity(service(nova_identity_protocol::SERVICE));
        let request = Request::Administer { password: PASSWORD };
        let Ok((Reply::Shared, Some(administration))) = identity.ask(&request, Some(TIMEOUT))
        else {
            panic!("amministrazione rifiutata");
        };
        let mut window = Window {
            door,
            vpn,
            administration,
        };
        drop(reach((PUBLIC, ECHO).into()));
        check_confirmation(&window);
        check_errors(&window);

        // Una VPN conservata non fa partire nulla.
        let text = configuration(EVERYTHING, SERVER_KEY, NAMED);
        let id = window.add("Casa", &text);
        let encrypted = report();
        sleep(Duration::from_secs(1));
        assert_eq!(window.state().phase, Phase::Idle);
        assert_eq!(report(), encrypted, "collegamento non richiesto");

        check_everything(&window, id);
        check_silence(&window);
        check_fault(&mut window, id);
        check_partial(&window);
        check_clock(&window, id);

        // Il servizio di rete si interrompe: riparte con il traffico già fermo, e la VPN lo riprende.
        watch(true);
        window.connect(id);
        const PAUSE: Duration = Duration::from_secs(3);
        sleep(PAUSE);
        ("guasto.prova", ECHO)
            .to_socket_addrs()
            .map(drop)
            .unwrap_err();
        // L'interruzione può durare meno di un'occhiata: la rivelano le chiavi nuove.
        let start = Instant::now();
        loop {
            let state = window.wait(Phase::Connected, &[Phase::Silent], TIMEOUT);
            if state.last_handshake.is_some_and(|age| age < PAUSE) {
                break;
            }
            assert!(start.elapsed() < TIMEOUT, "{state:?}");
            sleep(Duration::from_millis(20));
        }
        println!("VPN ripresa con un altro servizio di rete");
        // La sessione finisce con la VPN attiva: la conclude il sistema.
    }
}
