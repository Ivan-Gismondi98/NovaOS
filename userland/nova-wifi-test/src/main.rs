//! Programma avviato come accesso e poi come sessione, che usa il Wi-Fi come farebbe una finestra. Reti, password e porte sono anche in
//! `network/nova-wifi-router`, e ciò che passa in aria lo controlla `cargo nova`: vanno cambiati insieme.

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
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpStream};
    use std::os::nova::take_service;
    use std::thread::{scope, sleep};
    use std::time::{Duration, Instant};

    use nova_identity_client::{Identity, Reply, Request};
    use nova_rt::ipc::{Channel, Handle, Message};
    use nova_supervision::{session, system};
    use nova_wifi_client::{Door, Error, Failure, Phase, SERVICE, Security, State, Wifi};

    const TIMEOUT: Duration = Duration::from_secs(30);
    const NAME: &[u8] = b"NOVA prova";
    const OPEN_NAME: &[u8] = b"NOVA aperta";
    const PASSPHRASE: &str = "buongiorno a tutti";
    /// Le due reti WPA3: con il modo più vecchio di usare la password, e con quello diretto.
    const WPA3: [(&[u8], Ipv4Addr); 2] = [
        (b"NOVA tre", Ipv4Addr::new(10, 0, 10, 1)),
        (b"NOVA diretta", Ipv4Addr::new(10, 0, 11, 1)),
    ];
    const WPA3_PASSPHRASE: &str = "buonasera a tutti";
    /// Non dice il proprio nome. La password è la stessa.
    const HIDDEN: &[u8] = b"NOVA nascosta";
    const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 9, 1);
    /// Indirizzo dato dal costruttore alla scheda.
    const FACTORY: [u8; 6] = [0x52, 0x54, 0, 0x4e, 0x4f, 0x56];
    const ECHO: u16 = 7;
    /// Porta che spegne il router per qualche secondo.
    const CONTROL: u16 = 11;
    /// Porta che collega il cavo per qualche secondo, e computer che si raggiunge solo da lì.
    const CABLE: u16 = 12;
    /// Porta che fa arrivare una falsa chiusura del collegamento.
    const GOODBYE: u16 = 13;
    const WIRED: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 100);
    /// Non deve mai passare in chiaro.
    const TEXT: &[u8] = b"testo che nessuno deve leggere";
    /// Byte per misurare la velocità, che tornano indietro.
    const LENGTH: usize = 1_000_000;

    fn phase_of(wifi: &Wifi, phase: Phase) -> State {
        let start = Instant::now();
        loop {
            let state = wifi.state().unwrap();
            if state.phase == phase {
                return state;
            }
            assert!(start.elapsed() < TIMEOUT, "attesa {phase:?}: {state:?}");
            sleep(Duration::from_millis(20));
        }
    }

    /// Perché un collegamento non riesce.
    #[track_caller]
    fn failure(wifi: &Wifi, name: &[u8], passphrase: Option<&str>) -> Failure {
        wifi.connect(name, passphrase, false).unwrap();
        let state = phase_of(wifi, Phase::Idle);
        assert!(state.ssid.is_empty());
        state.failure.unwrap()
    }

    /// Il sistema può non avere ancora un indirizzo.
    #[track_caller]
    fn reach(address: Ipv4Addr, port: u16) -> TcpStream {
        let start = Instant::now();
        loop {
            match TcpStream::connect_timeout(&(address, port).into(), Duration::from_secs(1)) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
                    return stream;
                }
                Err(error) => assert!(start.elapsed() < TIMEOUT, "{error}"),
            }
            sleep(Duration::from_millis(50));
        }
    }

    fn echo(stream: &mut TcpStream) {
        stream.write_all(TEXT).unwrap();
        let mut answer = [0; TEXT.len()];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(answer, TEXT);
    }

    fn names(wifi: &Wifi) -> Vec<Vec<u8>> {
        let saved = wifi.saved().unwrap();
        saved.into_iter().map(|network| network.ssid).collect()
    }

    /// Il computer si presenta con l'indirizzo della scheda solo alla rete per cui lo si chiede.
    fn choose_address(wifi: &Wifi) {
        let (name, router) = WPA3[0];
        let find = |name: &[u8]| {
            let mut saved = wifi.saved().unwrap().into_iter();
            saved.find(|network| network.ssid == name).unwrap()
        };
        let (before, other) = (find(name), find(NAME));
        assert!(!before.is_card && before.address.is_some() && before.address != other.address);
        // Non è in uso: vale dal prossimo collegamento.
        wifi.choose_address(name, true).unwrap();
        wifi.connect_saved(name).unwrap();
        phase_of(wifi, Phase::Connected);
        echo(&mut reach(router, ECHO));
        let network = find(name);
        assert_eq!((network.address, network.is_card), (Some(FACTORY), true));
        assert_eq!(find(NAME), other);
        // Una password riscritta non cambia la scelta.
        wifi.connect(name, Some(WPA3_PASSPHRASE), false).unwrap();
        phase_of(wifi, Phase::Connected);
        assert_eq!(find(name), network);
        // È in uso: si ricollega con l'indirizzo di prima.
        wifi.choose_address(name, false).unwrap();
        assert_ne!(wifi.state().unwrap().phase, Phase::Connected);
        phase_of(wifi, Phase::Connected);
        echo(&mut reach(router, ECHO));
        assert_eq!(find(name), before);
        let refused = Err(Error::Refused(Failure::NotSaved));
        assert_eq!(wifi.choose_address(b"assente", true), refused);
        println!("Wi-Fi: indirizzo della scheda scelto e lasciato");
    }

    fn search(wifi: &Wifi) {
        let before = wifi.state().unwrap().searches;
        wifi.search().unwrap();
        let start = Instant::now();
        while wifi.state().unwrap().searches == before {
            assert!(start.elapsed() < TIMEOUT, "ricerca non conclusa");
            sleep(Duration::from_millis(20));
        }
    }

    fn measure() {
        let mut stream = reach(ROUTER, ECHO);
        let data: Vec<u8> = (0..LENGTH).map(|index| (index * 7) as u8).collect();
        let start = Instant::now();
        let mut answer = vec![0; LENGTH];
        scope(|scope| {
            let mut writer = stream.try_clone().unwrap();
            let data = &data;
            scope.spawn(move || writer.write_all(data).unwrap());
            stream.read_exact(&mut answer).unwrap();
        });
        assert!(answer == data);
        // Ogni byte passa due volte.
        let megabits = (2 * 8 * LENGTH) as f64 / 1e6 / start.elapsed().as_secs_f64();
        println!("Wi-Fi: {megabits:.1} Mbit/s in emulazione");
    }

    fn service(name: &str) -> Channel {
        let channel = take_service(name).and_then(Handle::from_raw);
        Channel(channel.unwrap_or_else(|| panic!("servizio {name} assente")))
    }

    /// La prima volta crea l'amministratore, poi entra di nuovo.
    pub(super) fn log_in() {
        const NAME: &str = "ada";
        const PASSWORD: &str = "una frase lunga";
        let identity = Identity(service(nova_identity_protocol::SERVICE));
        let timeout = Some(TIMEOUT);
        let request = match identity.ask(&Request::Status, timeout) {
            Ok((Reply::Answer(false), _)) => Request::SetUp {
                name: NAME,
                password: PASSWORD,
            },
            _ => Request::LogIn {
                name: NAME,
                password: PASSWORD,
            },
        };
        let Ok((Reply::Ticket(ticket), _)) = identity.ask(&request, timeout) else {
            panic!("utente non creato, o accesso non riuscito");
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
        let wifi = Door(service(SERVICE)).open().unwrap();
        if wifi.saved().unwrap().is_empty() {
            first_session(&wifi);
        } else {
            second_session(&wifi);
            std::process::exit(session::SHUT_DOWN_CODE as i32);
        }
    }

    /// Il computer torna da solo alla rete conservata, senza che nessuno la scelga.
    fn second_session(wifi: &Wifi) {
        let (name, router) = WPA3[1];
        let state = phase_of(wifi, Phase::Connected);
        assert_eq!(&*state.ssid, name);
        echo(&mut reach(router, ECHO));
        println!("Wi-Fi: rete conservata, collegamento automatico");

        // Dimenticata quella resta la nascosta, che va chiamata per nome.
        wifi.forget(name).unwrap();
        assert_eq!(names(wifi), [HIDDEN]);
        assert_ne!(wifi.state().unwrap().phase, Phase::Connected);
        let state = phase_of(wifi, Phase::Connected);
        assert_eq!(&*state.ssid, HIDDEN);
        println!("Wi-Fi: rete nascosta ritrovata");

        wifi.forget(HIDDEN).unwrap();
        assert!(wifi.saved().unwrap().is_empty());
        let refused = Err(Error::Refused(Failure::NotSaved));
        assert_eq!(wifi.connect_saved(HIDDEN), refused);
        println!("Wi-Fi: prove concluse");
    }

    fn first_session(wifi: &Wifi) {
        let state = wifi.state().unwrap();
        assert_eq!((state.phase, state.failure), (Phase::Idle, None));
        assert!(
            TcpStream::connect_timeout(&(ROUTER, ECHO).into(), Duration::from_secs(1)).is_err()
        );

        // Il router può essere ancora in avvio.
        let start = Instant::now();
        let networks = loop {
            search(wifi);
            let networks = wifi.networks().unwrap();
            if networks.len() >= 5 {
                break networks;
            }
            assert!(start.elapsed() < 2 * TIMEOUT, "{networks:?}");
        };
        let expected = [
            (NAME, Security::Wpa2),
            (OPEN_NAME, Security::Open),
            (WPA3[0].0, Security::Wpa3),
            (WPA3[1].0, Security::Wpa3),
        ];
        for (name, security) in expected {
            let count = networks.iter().filter(|it| it.ssid == name).count();
            assert_eq!(count, 1, "{networks:?}");
            let network = networks.iter().find(|it| it.ssid == name).unwrap();
            assert_eq!(network.security, security);
            assert!((-90..0).contains(&network.signal));
        }
        // Trovare una rete aperta non basta per usarla.
        assert_eq!(wifi.state().unwrap().phase, Phase::Idle);
        println!("Wi-Fi: reti trovate");

        let refused = Err(Error::Refused(Failure::Passphrase));
        assert_eq!(wifi.connect(NAME, Some("corta"), false), refused);
        assert_eq!(failure(wifi, NAME, None), Failure::Security);
        assert_eq!(
            failure(wifi, OPEN_NAME, Some(PASSPHRASE)),
            Failure::Security
        );
        assert_eq!(
            failure(wifi, b"assente", Some(PASSPHRASE)),
            Failure::NotFound
        );
        let wrong = failure(wifi, NAME, Some("buonanotte a tutti"));
        assert_eq!(wrong, Failure::WrongPassphrase);
        println!("Wi-Fi: scelte sbagliate rifiutate");

        wifi.connect(NAME, Some(PASSPHRASE), false).unwrap();
        let state = phase_of(wifi, Phase::Connected);
        assert_eq!((&*state.ssid, state.failure), (NAME, None));
        let mut stream = reach(ROUTER, ECHO);
        echo(&mut stream);
        println!("Wi-Fi: collegato, connessione aperta");

        // La ricerca non interrompe la connessione.
        search(wifi);
        echo(&mut stream);
        assert!(wifi.state().unwrap().signal.is_some());
        assert_eq!(wifi.networks().unwrap().len(), 5);
        measure();

        let mut control = reach(ROUTER, CONTROL);
        control.write_all(b"s").unwrap();
        let state = phase_of(wifi, Phase::Waiting);
        assert!(state.failure.is_some());
        phase_of(wifi, Phase::Connected);
        // Lo stesso indirizzo: la connessione riprende da sola.
        echo(&mut stream);
        echo(&mut reach(ROUTER, ECHO));
        println!("Wi-Fi: rete ritrovata dopo un'interruzione");

        // Con il cavo collegato si passa da quello, e poi si torna al Wi-Fi, che non si è mai scollegato.
        reach(ROUTER, CABLE).write_all(b"c").unwrap();
        echo(&mut reach(WIRED, ECHO));
        assert_eq!(wifi.state().unwrap().phase, Phase::Connected);
        echo(&mut reach(ROUTER, ECHO));
        println!("Wi-Fi: dal cavo alla rete, senza scollegarsi");

        wifi.disconnect().unwrap();
        let state = phase_of(wifi, Phase::Idle);
        assert_eq!((state.failure, state.ssid.len()), (None, 0));
        assert!(
            TcpStream::connect_timeout(&(ROUTER, ECHO).into(), Duration::from_secs(2)).is_err()
        );
        println!("Wi-Fi: rete lasciata");

        for (name, router) in WPA3 {
            let wrong = failure(wifi, name, Some(PASSPHRASE));
            assert_eq!(wrong, Failure::WrongPassphrase);
            wifi.connect(name, Some(WPA3_PASSPHRASE), false).unwrap();
            phase_of(wifi, Phase::Connected);
            let mut stream = reach(router, ECHO);
            echo(&mut stream);
            // Chi non ha le chiavi non può chiudere il collegamento.
            reach(router, GOODBYE).write_all(b"x").unwrap();
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(3) {
                assert_eq!(wifi.state().unwrap().phase, Phase::Connected);
                echo(&mut stream);
                sleep(Duration::from_millis(50));
            }
            println!("Wi-Fi: WPA3, falsa chiusura ignorata");
        }

        assert_eq!(
            failure(wifi, HIDDEN, Some(WPA3_PASSPHRASE)),
            Failure::NotFound
        );
        wifi.connect(HIDDEN, Some(WPA3_PASSPHRASE), true).unwrap();
        phase_of(wifi, Phase::Connected);
        println!("Wi-Fi: rete nascosta");

        // Si conservano solo le reti che hanno accettato la password.
        let saved = || names(wifi);
        while saved().len() < 4 {
            sleep(Duration::from_millis(20));
        }
        assert_eq!(saved(), [NAME, WPA3[0].0, WPA3[1].0, HIDDEN]);
        choose_address(wifi);
        wifi.connect_saved(NAME).unwrap();
        phase_of(wifi, Phase::Connected);
        wifi.forget(NAME).unwrap();
        wifi.disconnect().unwrap();
        wifi.forget(WPA3[0].0).unwrap();
        assert_eq!(saved(), [WPA3[1].0, HIDDEN]);
        sleep(Duration::from_secs(2));
        assert_eq!(wifi.state().unwrap().phase, Phase::Idle);
        println!("Wi-Fi: password conservate");
    }
}
