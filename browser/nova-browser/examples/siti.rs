//! La finestra, il motore vero e i siti simulati, su Linux. Le stesse regole si provano in QEMU: qui bastano pochi secondi.
//!
//! `cargo run --example siti -- <motore> <cartella>`. Con altri indirizzi alla fine apre invece quelli, attraverso
//! l'intermediario indicato da `HTTPS_PROXY`. `NOVA_AUTORITA` può indicare un'altra autorità di cui fidarsi, in formato DER.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

#[path = "../tests/comune/mod.rs"]
mod comune;

use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use comune::{Window, safe};
use nova_browser::{
    Browser, CLEAR, CONFIRM, FIND_PREVIOUS, FORGET, FORGET_SITE, NEW_TAB, PAGE, RELOAD, RETRY,
    RETURN, SAVE, SETTINGS, SETTINGS_LIST, STOP, TAB, start_local,
};
use nova_browser_network::Local;
use nova_display_protocol::Modifiers;
use nova_engine_client::{FIRST_TAB, OWN_TABS};
use nova_net_simulator::sites::{self, ADS, ANCIENT, BANK, HOME, NAMES, OLD, SHOP, Seen, Sites};
use nova_net_simulator::tls;
use nova_ui::Application as _;

const LIMIT: Duration = Duration::from_secs(20);

struct Test {
    window: Window,
    folder: PathBuf,
}

impl Test {
    fn wait(&mut self, what: &str, is_done: impl Fn(&mut Window) -> bool) {
        let begin = Instant::now();
        while !is_done(&mut self.window) {
            if begin.elapsed() > LIMIT {
                self.save("errore");
                let texts: Vec<_> = self.window.nodes().iter().map(|n| n.name.clone()).collect();
                panic!("{what}: {:?} {texts:?}", self.window.browser.title());
            }
            self.rest(1);
        }
        println!("{what}: {:?}", begin.elapsed());
    }

    /// Lascia lavorare il motore per qualche centesimo di secondo.
    fn rest(&mut self, times: u32) {
        for _ in 0..times {
            self.window.settle();
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn save(&mut self, name: &str) {
        self.window.view.invalidate();
        self.window.view.draw(&self.window.browser).unwrap();
        let frame = self.window.view.image().unwrap().frame();
        let size = self.window.size;
        let mut image = format!("P6\n{} {}\n255\n", size.0, size.1).into_bytes();
        let pixels = frame.as_chunks::<4>().0;
        image.extend(pixels.iter().flat_map(|pixel| &pixel[..3]));
        fs::write(self.folder.join(format!("{name}.ppm")), image).unwrap();
    }

    fn open(&mut self, address: &str, title: &str) {
        self.window.visit(address);
        let title = format!("{title} - NOVA Browser");
        self.wait(address, |window| {
            window.browser.title() == Some(&title) && window.has("Ricarica")
        });
        self.rest(20);
    }

    fn refused(&mut self, address: &str, text: &str) {
        self.window.visit(address);
        self.wait(address, |window| window.has(text));
        assert!(!self.window.has("Cifrata"));
    }
}

fn main() {
    let mut arguments = env::args_os().skip(1);
    let (Some(program), Some(folder)) = (arguments.next(), arguments.next()) else {
        panic!("uso: siti <motore> <cartella> [indirizzi]");
    };
    let folder = PathBuf::from(folder);
    fs::create_dir_all(&folder).unwrap();
    let addresses: Vec<String> = arguments.map(|text| text.into_string().unwrap()).collect();
    let mut system = Local::default();
    let mut authority = tls::AUTHORITY.to_vec();
    let sites = Sites::start().unwrap();
    if addresses.is_empty() {
        let names = NAMES.into_iter().chain(tls::REFUSED);
        for name in names.chain([ANCIENT, HOME]) {
            for (port, address) in [(80, sites.plain), (443, sites.encrypted)] {
                system.servers.insert((name.into(), port), address);
            }
        }
    } else {
        let proxy = env::var("HTTPS_PROXY").unwrap();
        let proxy = proxy.trim_start_matches("http://").trim_end_matches('/');
        system.proxy = Some(proxy.replace("localhost", "127.0.0.1").parse().unwrap());
        if let Some(path) = env::var_os("NOVA_AUTORITA") {
            authority = fs::read(path).unwrap();
        }
    }
    let own = folder.join("dati");
    let _ = fs::remove_dir_all(&own);
    fs::create_dir_all(&own).unwrap();
    let open = || {
        let (program, system) = (program.clone(), system.clone());
        let authority = authority.clone();
        let browser = Browser::new(Box::new(move |size, _| {
            start_local(program.as_ref(), size, system.clone(), &[&authority])
        }));
        Window::with(browser.with_cookies(safe(&own)))
    };
    let window = open();
    let mut test = Test { window, folder };
    test.wait("motore pronto", |window| window.has("Pronto."));
    // Il motore ha preparato i programmi con cui disegna, prima di vedere un sito.
    test.wait("programmi pronti", |_| own.join("programmi").exists());
    if addresses.is_empty() {
        check(&mut test, &sites.seen);
        check_cookies(&mut test, &sites.seen, open);
        println!("Tutto come previsto");
    } else {
        look(&mut test, &addresses);
    }
}

/// Apre siti veri e ne conserva le immagini. L'esito lo giudica chi le guarda.
fn look(test: &mut Test, addresses: &[String]) {
    for (index, address) in addresses.iter().enumerate() {
        test.window.visit(address);
        let begin = Instant::now();
        test.rest(20);
        while test.window.has("Interrompi") && begin.elapsed() < LIMIT * 2 {
            test.rest(10);
        }
        // Molte pagine mostrano il resto poco dopo.
        test.rest(500);
        println!(
            "{address}: {:?} in {:?}",
            test.window.browser.title(),
            begin.elapsed()
        );
        test.save(&format!("sito-{index}"));
    }
}

/// Disegni presi da un file, da una sua sfumatura, da un componente e, senza riuscirci, da un altro sito. Poi uno rimasto
/// dopo che la pagina ne ha tolto uno uguale, e uno scritto in un modo che XML non accetta.
fn check_icons(test: &mut Test, seen: &Seen) {
    test.open("negozio.prova/icone", "Icone");
    let top = test.window.find(PAGE).unwrap().bounds.y as usize;
    // La pagina intera arriva poco dopo.
    test.rest(100);
    test.save("icone");
    let width = test.window.size.0 as usize;
    let frame = test.window.view.image().unwrap().frame();
    let pixels = frame.as_chunks::<4>().0;
    let color = |row: usize| pixels[(top + 30 + 60 * row) * width + 30];
    for (row, expected) in [
        (0, [200, 0, 0]),
        (1, [0, 200, 0]),
        (2, [0, 0, 200]),
        (4, [200, 0, 200]),
        (5, [0, 200, 200]),
    ] {
        let color = color(row);
        let is_right = (0..3).all(|channel| color[channel].abs_diff(expected[channel]) < 3);
        assert!(is_right, "{row}: {color:?}");
    }
    assert!(color(3)[..3].iter().all(|channel| *channel > 200));
    let asked = seen.with("disegni.svg").len();
    assert_eq!(asked, 1, "una volta sola, e solo al proprio sito");
}

/// Le funzioni che NOVA aggiunge a Servo o vi accende, e una pagina che si ridisegna mentre lavora. Il titolo cambia
/// quando tutto è riuscito.
fn check_functions(test: &mut Test) {
    test.open("negozio.prova/affollata", "Viva");
    test.open("negozio.prova/funzioni", "abcdefghij");
}

/// Un testo cercato in una pagina.
fn check_find(test: &mut Test) {
    const CONTROL: Modifiers = Modifiers {
        shift: false,
        control: true,
        alt: false,
        system: false,
    };
    const PLAIN: Modifiers = Modifiers {
        control: false,
        ..CONTROL
    };
    test.open("negozio.prova/cerca", "Cerca");
    test.window.key(0x09, CONTROL);
    for (text, found) in [
        ("casa", "1 di 3"),
        ("casa grande", "1 di 1"),
        ("(di", "1 di 1"),
        ("nascosta", "Nessuno"),
        ("casa", "1 di 3"),
    ] {
        test.window.key(0x09, CONTROL);
        test.window.write(text);
        test.wait(text, |window| window.has(found));
        test.rest(20);
        test.save(&format!("cerca-{}", text.replace(' ', "-")));
    }
    // L'ultimo è in fondo alla pagina.
    test.window.click(FIND_PREVIOUS);
    test.wait("precedente", |window| window.has("3 di 3"));
    test.rest(30);
    test.save("cerca-in-fondo");
    test.window.key(0x3c, PLAIN);
    test.wait("da capo", |window| window.has("1 di 3"));
    test.window.key(0x29, PLAIN);
    assert!(test.window.find(FIND_PREVIOUS).is_none());
}

/// Notifiche con permesso, ed eliminazione di ciò che i siti hanno salvato, senza riavviare il motore.
fn check_settings(test: &mut Test) {
    test.open("negozio.prova/notifiche?subito", "Notifiche: denied");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    for (button, title) in [(None, "Non posso: denied"), (Some(CONFIRM), "Avvisato")] {
        test.open("negozio.prova/notifiche", "Notifiche");
        test.window.click_at(100.0, top + 25.0);
        test.wait("domanda", |window| {
            window.has("«negozio.prova» le mostrerà")
        });
        test.save("domanda");
        match button {
            Some(button) => test.window.click(button),
            None => test
                .window
                .key(0x29, nova_display_protocol::Modifiers::default()),
        }
        let title = format!("{title} - NOVA Browser");
        test.wait("risposta", |window| window.browser.title() == Some(&title));
    }
    test.rest(20);
    let message = test.window.browser.take_notification().unwrap();
    assert_eq!(message.title.as_str(), "negozio.prova: Pacco");
    assert!(test.window.browser.take_notification().is_none());
    test.open("negozio.prova/notifiche?ancora", "Avvisato");
    test.window.browser.take_notification().unwrap();

    test.open("banca.prova", "Banca");
    test.open("banca.prova/conto", "Ciao Anna");
    test.window.click(SETTINGS);
    test.wait("elenco", |window| {
        window.has("Elimina cookie e dati di banca.prova")
    });
    test.save("impostazioni");
    test.window.reach(SETTINGS_LIST, FORGET_SITE.item(1));
    test.save("impostazioni-sotto");
    test.window.click(FORGET_SITE.item(0));
    test.wait("eliminati", |window| !window.has("dati di banca.prova"));
    assert!(test.window.has("dati di negozio.prova"));
    test.open("banca.prova/conto", "Non sei entrato");
    test.window.click(SETTINGS);
    test.window.reach(SETTINGS_LIST, FORGET);
    test.window.click(FORGET);
    test.wait("eliminati tutti", |window| {
        window.has("Nessun sito ha salvato")
    });
}

/// File dati da un sito, che non prendono il posto della pagina.
fn check_files(test: &mut Test, seen: &Seen) {
    let kept = test.window.keep_files();
    test.open("negozio.prova/scarica", "Scarica");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    let tabs = test
        .window
        .nodes()
        .iter()
        .filter(|node| node.name == "Scarica")
        .count();
    for (y, name) in [(25.0, "Ricevuta perché.txt"), (85.0, "archivio nuovo.zip")] {
        test.window.click_at(100.0, top + y);
        test.wait(name, |window| window.has("vuole darti") && window.has(name));
        test.rest(20);
        test.save(&format!("file-{y}"));
        assert_eq!(test.window.browser.title(), Some("Scarica - NOVA Browser"));
        test.window.click(SAVE);
        test.wait("dove", |window| window.has("Scegli dove salvarlo"));
        test.save("file-dove");
        kept.0.borrow_mut().answer = Some(Some(name.into()));
        test.wait("salvato", |window| window.has("Salvato come"));
        test.window.click(STOP);
        test.rest(10);
        let now = test
            .window
            .nodes()
            .iter()
            .filter(|node| node.name == "Scarica")
            .count();
        assert_eq!(now, tabs);
    }
    let asked = std::mem::take(&mut kept.0.borrow_mut().asked);
    assert_eq!(
        asked[0],
        ("Ricevuta perché.txt".into(), sites::RECEIPT.into())
    );
    assert_eq!(asked[1], ("archivio nuovo.zip".into(), b"PK".into()));
    assert_eq!(seen.with("/ricevuta").len(), 1);

    test.window.click_at(100.0, top + 145.0);
    test.wait("lungo", |window| window.has("lungo.zip"));
    test.window.click(SAVE);
    test.wait("in arrivo", |window| window.has(" kB") || window.has(" MB"));
    test.save("file-in-arrivo");
    test.window.click(STOP);
    test.window.click_at(100.0, top + 205.0);
    test.wait("tagliato", |window| window.has("tagliato.zip"));
    test.window.click(SAVE);
    test.wait("interrotto", |window| window.has("si è interrotto"));
    test.window.click(STOP);
    assert!(kept.0.borrow().asked.is_empty());
}

/// Le schede condividono l'accesso, e una pagina ne apre solo se l'utente ha fatto qualcosa.
fn check_tabs(test: &mut Test, seen: &Seen) {
    let title = |test: &mut Test, title: &'static str| {
        test.wait(title, move |window| {
            window.browser.title() == Some(&format!("{title} - NOVA Browser"))
        });
        test.rest(30);
    };
    test.open("negozio.prova/schede", "Schede");
    assert!(seen.with("pubblicit").is_empty());
    let top = test.window.find(PAGE).unwrap().bounds.y;
    for (index, y) in [30.0, 90.0].into_iter().enumerate() {
        test.window.click_at(100.0, top + y);
        title(test, "Aperta");
        let own = OWN_TABS + index as u32;
        assert!(test.window.find(TAB.item(own)).is_some());
        test.save(&format!("schede-{index}"));
        test.window.click(TAB.item(FIRST_TAB));
        title(test, "Schede");
        test.window.click(TAB.item(own));
        title(test, "Aperta");
        // Solo la prima è stata aperta da un programma, e può chiudersi.
        test.window.click_at(100.0, top + 30.0);
        if index == 0 {
            title(test, "Schede");
            assert!(test.window.find(TAB.item(own)).is_none());
        }
    }
    test.window.click(NEW_TAB);
    test.open("negozio.prova/conto", "Ciao Anna");
    test.window.click(TAB.item(FIRST_TAB));
    title(test, "Schede");
    test.save("schede");
}

fn check(test: &mut Test, seen: &Seen) {
    test.open("negozio.prova", "Negozio");
    assert_eq!(test.window.address(), "https://negozio.prova/");
    assert!(test.window.has("Cifrata"));
    test.save("negozio");
    test.open("https://negozio.prova/sposta", "Arrivato");
    assert_eq!(test.window.address(), "https://negozio.prova/qui");
    test.open("vecchio.prova", "Negozio");
    assert!(test.window.has("Cifrata"));
    test.open("http://negozio.prova", "Negozio in chiaro");
    assert!(test.window.has("Non sicura"));
    test.save("in-chiaro");

    // Accesso con un modulo: il campo ha già il focus.
    test.open("negozio.prova/entra", "Entra");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(120.0, top + 88.0);
    test.rest(10);
    test.window.write("Anna");
    test.window
        .key(0x28, nova_display_protocol::Modifiers::default());
    test.wait("accesso", |window| {
        window.browser.title() == Some("Ciao Anna - NOVA Browser")
    });
    let sent = seen.with("POST https://negozio.prova/entra");
    assert_eq!(
        sent,
        ["POST https://negozio.prova/entra [] nome=Anna&parola="]
    );
    // Il cookie protetto non esce in chiaro.
    let before = seen.all().len();
    test.open("http://negozio.prova/", "Negozio in chiaro");
    let plain = seen.all()[before..].join("\n");
    assert!(!plain.contains("utente="), "{plain}");

    // Un altro sito, e che cosa ne può sapere il primo.
    test.open("banca.prova", "Banca");
    test.open("negozio.prova/curioso", "Rifiutato");
    assert_eq!(
        seen.with("banca.prova/saldo"),
        ["GET https://banca.prova/saldo []"]
    );
    test.window.visit("negozio.prova/furbo");
    test.wait("invio da un altro sito", |window| {
        window.browser.title() == Some("Pagamento - NOVA Browser")
    });
    let paid = seen.with("banca.prova/paga");
    assert_eq!(paid, ["POST https://banca.prova/paga [largo=si] somma=100"]);
    check_icons(test, seen);
    check_functions(test);
    check_find(test);
    test.open("negozio.prova/annunci", "Annunci mostrati");
    let ads = seen.with(ADS);
    assert_eq!(ads.len(), 2);
    assert!(ads.iter().all(|line| line.contains("[]")), "{ads:?}");
    let before = seen.all().len();
    test.open("negozio.prova/router", "Raggiunti: 0");
    test.open("http://negozio.prova/router", "Raggiunti: 0");
    assert!(seen.all()[before..].iter().all(|line| line.contains(SHOP)));
    test.refused("casa.prova", "nella tua rete");
    test.refused("http://192.168.1.1", "nella tua rete");
    test.refused("localhost", "nella tua rete");

    for (name, text) in tls::REFUSED.into_iter().zip([
        "è scaduto",
        "Nessuno di cui",
        "di un altro sito",
        "non è autentico",
        "non è autentico",
        "non è autentico",
        "non è autentico",
    ]) {
        test.refused(name, text);
        assert!(seen.with(&format!("https://{name}")).is_empty(), "{name}");
    }
    test.save("certificato");
    test.refused(ANCIENT, "cifrature vecchie");
    test.refused("inventato.prova", "non esiste");
    test.refused("negozio.prova/perso", "non esiste");
    test.window.click(RETURN);
    test.rest(20);

    // Un sito che annuncia quali fogli di stile sono suoi.
    test.open("negozio.prova/severo", "Severo");
    test.save("severo");
    // Il server se ne va senza rispondere, e il motore ripete la richiesta da solo.
    test.open("negozio.prova/distratto", "Distratto");
    assert_eq!(seen.with("/distratto").len(), 2);
    // Ciò che è arrivato resta, come negli altri browser.
    test.open("negozio.prova/tagliato", "Tagliato");
    test.window.visit("negozio.prova/infinito");
    test.wait("pagina infinita", |window| {
        window.browser.title() == Some("Infinito - NOVA Browser")
    });
    test.window.click(RELOAD);
    test.wait("interrotta", |window| window.has("Ricarica"));
    // La pagina seguente può usare una connessione che si sta ancora chiudendo.
    test.rest(20);
    test.window.visit("negozio.prova/muto");
    test.rest(50);
    test.window.click(RELOAD);
    test.wait("interrotta da me", |window| window.has("Hai interrotto"));
    test.window
        .browser
        .set_longest_visit(Duration::from_secs(1));
    test.window.click(RETRY);
    test.wait("nessuna risposta", |window| window.has("non risponde"));
    test.window.browser.set_longest_visit(LIMIT);

    check_tabs(test, seen);
    check_files(test, seen);
    test.open("negozio.prova/conto", "Ciao Anna");
    test.window.click(NEW_TAB);
    test.rest(10);
    test.save("inizio");
    test.window.click(CLEAR);
    test.window.click(CONFIRM);
    test.open("negozio.prova/conto", "Non sei entrato");
    check_settings(test);
    assert!(
        !sites::NAMES.contains(&HOME) && !seen.with(BANK).is_empty() && !seen.with(OLD).is_empty()
    );
}

/// Un accesso finisce con la finestra, se il sito non gli ha dato una scadenza. Un motore che si interrompe non toglie nulla.
fn check_cookies(test: &mut Test, seen: &Seen, open: impl Fn() -> Window) {
    test.open("negozio.prova/conto", "Non sei entrato");
    test.open("negozio.prova/entra", "Entra");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(120.0, top + 88.0);
    test.rest(10);
    test.window.write("Anna");
    test.window.key(0x28, Modifiers::default());
    test.wait("accesso di nuovo", |window| {
        window.browser.title() == Some("Ciao Anna - NOVA Browser")
    });
    // Più dell'attesa del motore.
    test.rest(100);
    test.window = open();
    test.wait("un'altra finestra", |window| window.has("Pronto."));
    test.open("negozio.prova/conto", "Non sei entrato");
    let asked = seen.with("GET https://negozio.prova/conto");
    assert!(asked.last().unwrap().ends_with(" [visto=si]"), "{asked:?}");
}
