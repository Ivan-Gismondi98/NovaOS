//! La finestra, il motore vero e i siti simulati, su Linux. Le stesse regole si provano in QEMU: qui bastano pochi secondi.
//!
//! `cargo run --example siti -- <motore> <cartella>`. Con altri indirizzi alla fine apre invece quelli, attraverso
//! l'intermediario indicato da `HTTPS_PROXY`. Con `NOVA_SECONDI` preme nella pagina e attende tanto: serve per i film.
//! `NOVA_AUTORITA` può indicare un'altra autorità di cui fidarsi, in formato DER.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

#[path = "../tests/comune/mod.rs"]
mod comune;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use comune::{Window, safe};
use nova_browser::{
    BACK, Browser, CANCEL, CLEAR, CONFIRM, FIND_PREVIOUS, FORGET, FORGET_SITE, FORWARD, Horn,
    NEW_TAB, Open, PAGE, PERMIT, PERMITS, PROTECT, Period, RELOAD, RETRY, RETURN, SAVE, SETTINGS,
    SETTINGS_LIST, SHIELD, SOUND_PERIOD, STOP, TAB, start_local,
};
use nova_browser_network::Local;
use nova_display_protocol::Modifiers;
use nova_engine_client::{FIRST_TAB, OWN_TABS};
use nova_net_simulator::sites::{
    self, ADS, ANCIENT, BANK, CHECKED, FAKE, HOME, LISTS, NAMES, OLD, REVOKED, SHOP, Seen, Sites,
    TRACKER,
};
use nova_net_simulator::tls;
use nova_ui::Application as _;

/// Quanti motori può tenere il browser: meno dei siti visitati, così qualcuno si chiude.
const ENGINES: usize = 3;
const LIMIT: Duration = Duration::from_secs(20);

struct Test {
    window: Window,
    folder: PathBuf,
    tapes: Tapes,
}

/// Un suono uscito dal browser.
#[derive(Default)]
struct Tape {
    periods: Vec<Period>,
    /// Periodi già usciti in quest'istante, e da quando esce il successivo.
    out: usize,
    since: Option<Instant>,
}

impl Tape {
    /// Istanti usciti, compresa la parte del periodo in corso.
    fn heard(&mut self) -> f64 {
        const LENGTH: f64 = SOUND_PERIOD as f64 / 48_000.0;
        while let Some(since) = self.since
            && since.elapsed().as_secs_f64() >= LENGTH
        {
            self.out += 1;
            let is_more = self.out < self.periods.len();
            self.since = is_more.then(|| since + Duration::from_secs_f64(LENGTH));
        }
        let part = self
            .since
            .map_or(0.0, |since| since.elapsed().as_secs_f64());
        self.out as f64 * LENGTH + part
    }

    /// Quante volte in un ventesimo di secondo l'onda risale, da quest'istante: per 400 oscillazioni al secondo sono 20.
    fn note(&self, time: f64) -> usize {
        let samples: Vec<i16> = self
            .periods
            .iter()
            .flatten()
            .map(|frame| frame[0])
            .collect();
        let start = (time * 48_000.0) as usize;
        let part = &samples[start..start + 2400];
        part.windows(2)
            .filter(|pair| pair[0] < 0 && pair[1] >= 0)
            .count()
    }
}

type Tapes = Arc<Mutex<Vec<Arc<Mutex<Tape>>>>>;

/// Un altoparlante che fa uscire il suono alla velocità giusta, senza farsi sentire.
struct Speaker(Arc<Mutex<Tape>>);

impl Horn for Speaker {
    fn play(&mut self, period: &Period) -> bool {
        let mut tape = self.0.lock().unwrap();
        tape.heard();
        tape.periods.push(*period);
        tape.since.get_or_insert_with(Instant::now);
        true
    }

    fn waiting(&mut self) -> Option<u32> {
        let mut tape = self.0.lock().unwrap();
        tape.heard();
        Some((tape.periods.len() - tape.out) as u32)
    }
}

fn speakers(tapes: &Tapes) -> Open {
    let tapes = Arc::clone(tapes);
    Arc::new(move || {
        let tape = Arc::<Mutex<Tape>>::default();
        tapes.lock().unwrap().push(Arc::clone(&tape));
        Some(Box::new(Speaker(tape)))
    })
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
        let names = names.chain([ANCIENT, HOME, TRACKER, FAKE]);
        for name in names.chain([REVOKED, CHECKED, LISTS]) {
            for (port, address) in [(80, sites.plain), (443, sites.encrypted)] {
                system.servers.insert((name.into(), port), address);
            }
        }
    } else {
        system = Local::through_proxy().unwrap();
        if let Some(path) = env::var_os("NOVA_AUTORITA") {
            authority = fs::read(path).unwrap();
        }
    }
    // Con poca memoria il motore è uno solo, e tutto il resto deve andare allo stesso modo.
    let most = if env::var_os("NOVA_UN_MOTORE").is_some() {
        1
    } else {
        ENGINES
    };
    let own = folder.join("dati");
    let _ = fs::remove_dir_all(&own);
    fs::create_dir_all(&own).unwrap();
    let tapes = Tapes::default();
    let open = || {
        let speakers = speakers(&tapes);
        let (program, system) = (program.clone(), system.clone());
        let authority = authority.clone();
        let browser = Browser::new(Box::new(move |size, _| {
            let speakers = Arc::clone(&speakers);
            start_local(
                program.as_ref(),
                "Europe/Rome",
                size,
                system.clone(),
                &[&authority],
                speakers,
            )
        }));
        Window::with(browser.with_cookies(safe(&own)).with_engines(most))
    };
    let window = open();
    let mut test = Test {
        window,
        folder,
        tapes: Arc::clone(&tapes),
    };
    test.wait("motore pronto", |window| window.has("Pronto."));
    // Il motore ha preparato i programmi con cui disegna, prima di vedere un sito.
    test.wait("programmi pronti", |_| own.join("programmi").exists());
    if addresses.is_empty() {
        check_video(&mut test, &sites.seen);
        check_pieces(&mut test);
        check_controls(&mut test);
        check_big_file(&mut test);
        if most > 1 {
            check_permits(&mut test);
            check_engines(&mut test, &sites.seen);
        }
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
        // Un clic nella pagina fa partire un film: quanto è fluido lo scrive il motore.
        if let Ok(time) = env::var("NOVA_SECONDI") {
            test.window.click_at(400.0, 330.0);
            let begin = Instant::now();
            while begin.elapsed().as_secs() < time.parse().unwrap() {
                test.window.settle();
                test.window.view.draw(&test.window.browser).unwrap();
                thread::sleep(Duration::from_millis(2));
            }
            test.save(&format!("film-{index}"));
        }
    }
}

/// Disegni presi da un file, da una sua sfumatura, da un componente e, senza riuscirci, da un altro sito. Poi uno rimasto
/// dopo che la pagina ne ha tolto uno uguale, uno scritto in un modo che XML non accetta, e uno che cambia dentro.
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
        (6, [200, 200, 0]),
    ] {
        let color = color(row);
        let is_right = (0..3).all(|channel| color[channel].abs_diff(expected[channel]) < 3);
        assert!(is_right, "{row}: {color:?}");
    }
    assert!(color(3)[..3].iter().all(|channel| *channel > 200));
    let asked = seen.with("disegni.svg").len();
    assert_eq!(asked, 1, "una volta sola, e solo al proprio sito");
}

/// Un video con il suo suono: si sente solo dopo un clic, e immagini e note cambiano insieme.
fn check_video(test: &mut Test, seen: &Seen) {
    const COLORS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
    let title = |test: &mut Test, title: &'static str| {
        test.wait(title, move |window| {
            window.browser.title() == Some(&format!("{title} - NOVA Browser"))
        });
    };
    let color = |test: &mut Test| {
        test.window.view.draw(&test.window.browser).unwrap();
        let top = test.window.find(PAGE).unwrap().bounds.y as usize;
        let width = test.window.size.0 as usize;
        let frame = test.window.view.image().unwrap().frame();
        let pixel = frame.as_chunks::<4>().0[(top + 200) * width + 300];
        COLORS
            .iter()
            .position(|color| (0..3).all(|part| pixel[part].abs_diff(color[part]) < 90))
    };
    test.open("negozio.prova/video", "Premi sul video");
    // Il file lungo non si scarica tutto: dopo il salto riparte da lontano.
    assert!(seen.with("/lungo.wav").len() >= 2);
    let sounds = test.tapes.lock().unwrap().len();
    assert_eq!(sounds, 0, "un video in silenzio non manda nulla");
    test.save("video-fermo");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(300.0, top + 200.0);
    title(test, "Suona");
    let mut before = color(test);
    let (mut worst, mut changes, mut begin) = (0.0_f64, 0, Instant::now());
    let tape = Arc::clone(test.tapes.lock().unwrap().last().unwrap());
    let time = env::var("NOVA_SECONDI").map_or(8, |text| text.parse().unwrap());
    while begin.elapsed() < Duration::from_secs(time) {
        test.window.settle();
        let now = color(test);
        let heard = tape.lock().unwrap().heard();
        if now != before {
            let place = now.unwrap();
            assert_eq!(Some((place + 3) % 4), before, "a {heard}");
            assert_eq!((heard.round() as usize) % 4, place, "a {heard}");
            worst = worst.max((heard - heard.round()).abs());
            before = now;
            changes += 1;
        }
        thread::sleep(Duration::from_millis(2));
    }
    println!("video: {changes} cambi, al massimo {worst:.3} s tra immagine e suono");
    assert!(changes >= time as usize - 1);
    assert!(worst < 0.05);
    for second in 0..time as usize - 1 {
        let ups = tape.lock().unwrap().note(second as f64 + 0.5);
        let expected = 20 << (second % 4);
        assert!(
            ups.abs_diff(expected) <= expected / 10 + 1,
            "{second}: {ups}"
        );
    }
    test.save("video");

    test.window.click_at(300.0, top + 200.0);
    title(test, "In pausa");
    test.rest(20);
    let heard = tape.lock().unwrap().heard();
    test.rest(20);
    assert!((tape.lock().unwrap().heard() - heard).abs() < f64::EPSILON);
    // Avanti fino agli ultimi secondi.
    test.window.click_at(300.0, top + 200.0);
    title(test, "Suona");
    test.window.key(0x4f, Modifiers::default());
    begin = Instant::now();
    title(test, "Finito");
    assert!((3.5..8.0).contains(&begin.elapsed().as_secs_f64()));
    // Una pagina che se ne va porta via il suo suono.
    test.window.click_at(300.0, top + 200.0);
    title(test, "Suona");
    test.open("negozio.prova", "Negozio");
    let tape = Arc::clone(test.tapes.lock().unwrap().last().unwrap());
    test.rest(20);
    let heard = tape.lock().unwrap().heard();
    test.rest(30);
    assert!((tape.lock().unwrap().heard() - heard).abs() < f64::EPSILON);
}

/// Un sito che consegna il film a tratti: finiti quelli il film attende, e poi riprende dove era.
fn check_pieces(test: &mut Test) {
    let before = test.tapes.lock().unwrap().len();
    test.open("negozio.prova/pezzi", "Premi sul film");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(300.0, top + 200.0);
    for title in ["Suona", "Attende", "Riprende", "Salta a 2.6", "Finito"] {
        test.wait(title, move |window| {
            let shown = window.browser.title().unwrap_or_default();
            assert!(!shown.starts_with("Errore"), "{shown}");
            shown == format!("{title} - NOVA Browser")
        });
        test.save(&format!("pezzi-{title}"));
    }
    // Con l'attesa il suono si interrompe, e quello dopo comincia dove il primo è arrivato. Poi ci sono i salti.
    let tapes = test.tapes.lock().unwrap();
    let [first, second, ..] = &tapes[before..] else {
        panic!("{} suoni", tapes.len() - before)
    };
    let (mut first, mut second) = (first.lock().unwrap(), second.lock().unwrap());
    let place = first.heard();
    let whole = place + second.heard();
    println!("film a tratti: attesa a {place:.2} s, in tutto {whole:.2} s di suono");
    assert!((1.4..1.8).contains(&place) && (3.9..4.1).contains(&whole));
    for note in 0..4 {
        let time = f64::from(note) + 0.2;
        let ups = if time < place {
            first.note(time)
        } else {
            second.note(time + 0.2 - place)
        };
        let expected = 20 << note;
        assert!(ups.abs_diff(expected) <= expected / 10 + 1, "{note}: {ups}");
    }
}

/// I comandi che il browser disegna sopra a un video che li chiede.
fn check_controls(test: &mut Test) {
    test.open("negozio.prova/comandi", "Comandi pronti");
    test.rest(30);
    test.save("comandi");
    let bar = test.window.find(PAGE).unwrap().bounds.y + 410.0;
    for (x, title) in [
        (24.0, "Suona"),
        (200.0, "Saltato"),
        (24.0, "In pausa"),
        (545.0, "Muto"),
        (595.0, "Volume a metà"),
    ] {
        test.window.click_at(x, bar);
        test.wait(title, move |window| {
            window.browser.title() == Some(&format!("{title} - NOVA Browser"))
        });
        test.save(&format!("comandi-{x}"));
    }
}

/// Le funzioni che NOVA aggiunge a Servo o vi accende, e una pagina che si ridisegna mentre lavora. Il titolo cambia
/// quando tutto è riuscito.
fn check_functions(test: &mut Test) {
    test.open("negozio.prova/affollata", "Viva");
    // WebAssembly: in una pagina, in secondo piano, e vietato da una pagina.
    test.open("negozio.prova/calcolo", "Calcolo riuscito");
    test.open("negozio.prova/funzioni", "abcdefghijkl");
    test.open(
        "negozio.prova/lingua",
        "Lingua it-IT 05/01/2026 12.345,6 true true",
    );
    test.open("negozio.prova/fuso", "Fuso Europe/Rome -60,-120 12:00:00");
}

/// Memoria dei motori, in megabyte.
fn memory() -> u64 {
    engines().into_iter().sum::<u64>() / 1024
}

/// Memoria di ogni motore, in kilobyte.
fn engines() -> Vec<u64> {
    let own = std::process::id().to_string();
    let processes = fs::read_dir("/proc").unwrap().flatten();
    let status = processes.filter_map(|entry| fs::read_to_string(entry.path().join("status")).ok());
    let value = |text: &str, name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name));
        line.and_then(|line| line.split_whitespace().next().map(str::to_owned))
    };
    let engine = status.filter(|text| value(text, "PPid:").as_ref() == Some(&own));
    engine
        .filter_map(|text| value(&text, "VmRSS:")?.parse::<u64>().ok())
        .collect()
}

/// Un altro sito, in un altro motore. Quello di prima resta com'era, anche tornando, e alla fine i motori non sono troppi.
fn check_engines(test: &mut Test, seen: &Seen) {
    test.open("negozio.prova/scarica", "Scarica");
    // Uno è già pronto per il prossimo sito.
    assert_eq!(engines().len(), 2);
    test.open("banca.prova", "Banca");
    test.rest(20);
    assert_eq!(engines().len(), 3);
    let before = seen.all().len();
    for (button, title) in [(BACK, "Scarica"), (FORWARD, "Banca"), (BACK, "Scarica")] {
        test.window.click(button);
        let title = format!("{title} - NOVA Browser");
        test.wait("nell'altro motore", |window| {
            window.browser.title() == Some(&title)
        });
        test.rest(10);
    }
    assert_eq!(seen.all()[before..], [""; 0], "le pagine erano rimaste lì");
    // Altri due siti: uno dei motori si chiude, e la sua pagina si ricarica quando serve.
    for address in ["vecchio.prova", "http://annunci.prova/punto.png"] {
        test.window.visit(address);
        test.wait(address, |window| window.has("Ricarica"));
        test.rest(50);
    }
    let memory = engines();
    println!("motori: memoria di ognuno in KB {memory:?}");
    assert_eq!(memory.len(), ENGINES);
    test.window.click(BACK);
    test.window.click(BACK);
    test.wait("motore chiuso", |window| {
        window.browser.title() == Some("Scarica - NOVA Browser")
    });
}

/// Un file aperto da solo si scarica a mano a mano: qui sono 183 MB, e un film ne ha anche di più.
fn check_big_file(test: &mut Test) {
    test.open("negozio.prova/affollata", "Viva");
    let before = memory();
    test.window.visit("negozio.prova/enorme.wav");
    let begin = Instant::now();
    let mut most = 0;
    while begin.elapsed() < Duration::from_secs(4) {
        test.rest(1);
        most = most.max(memory());
    }
    println!("file da 183 MB: memoria del motore da {before} a {most} MB");
    assert!(before > 50 && most < before + 100);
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

/// Un tracciatore a cui non arriva nulla, finché l'utente non lo vuole; una password in chiaro; un nome che inganna.
fn check_shield(test: &mut Test, seen: &Seen) {
    test.open("http://negozio.prova/seguito", "Nessuno ti segue");
    assert!(test.window.has("Web Shield: 2 richieste fermate"));
    assert!(seen.with(TRACKER).is_empty());
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(120.0, top + 85.0);
    test.wait("password in chiaro", |window| {
        window.has("Questa pagina non è cifrata")
    });
    test.window.click(CONFIRM);
    test.window.click(SHIELD);
    test.save("scudo");
    test.window.click(PROTECT);
    test.wait("senza scudo", |window| {
        window.browser.title() == Some("Ti hanno seguito - NOVA Browser")
    });
    assert_eq!(seen.with(TRACKER).len(), 2);
    test.window.click(SHIELD);
    test.window.click(PROTECT);
    test.wait("di nuovo", |window| {
        window.browser.title() == Some("Nessuno ti segue - NOVA Browser")
    });
    assert_eq!(seen.with(TRACKER).len(), 2);

    test.open("negozio.prova/inganno", "Inganno");
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(80.0, top + 85.0);
    test.wait("nome che inganna", |window| {
        window.has("non è «negozio.prova»")
    });
    test.rest(100);
    test.save("inganno");
    assert!(test.window.has("non è «negozio.prova»"));
    test.window.click(RETURN);
    test.wait("tornato", |window| {
        window.browser.title() == Some("Inganno - NOVA Browser")
    });
    let before = seen.with(FAKE).len();
    test.window.visit(FAKE);
    test.rest(50);
    assert_eq!(seen.with(FAKE).len(), before, "scritto: nessuna richiesta");
    test.window.click(RETURN);
    test.rest(20);
}

/// File dati da un sito, che non prendono il posto della pagina.
fn check_files(test: &mut Test, seen: &Seen) {
    let kept = test.window.keep_files();
    let before = seen.with("/ricevuta").len();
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
    assert_eq!(seen.with("/ricevuta").len(), before + 1);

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
        // Con un motore solo il numero è quello scelto da lui.
        let mut others = (FIRST_TAB + 1..FIRST_TAB + 20).chain(OWN_TABS..OWN_TABS + 20);
        let own = others.find(|number| test.window.find(TAB.item(*number)).is_some());
        let own = own.unwrap();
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
    test.open("negozio.prova/seguito", "Nessuno ti segue");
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
    let before = seen.with(ADS).len();
    test.open("negozio.prova/annunci", "Annunci mostrati");
    let ads = &seen.with(ADS)[before..];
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
    test.open(CHECKED, "Sito");
    test.refused(REVOKED, "ha revocato");
    assert_eq!(seen.with(LISTS).len(), 2);
    assert!(seen.with(&format!("https://{REVOKED}")).is_empty());
    test.refused(ANCIENT, "cifrature vecchie");
    test.refused("inventato.prova", "non esiste");
    test.refused("negozio.prova/perso", "non esiste");
    test.window.click(RETURN);
    test.rest(20);

    // La pagina di prima è ancora in memoria, e Servo non dice che è già intera.
    test.open("negozio.prova/qui", "Arrivato");
    test.refused("inventato.prova", "non esiste");
    test.rest(50);
    test.window.click(RETURN);
    test.wait("tornata intera", |window| {
        window.browser.title() == Some("Arrivato - NOVA Browser") && window.has("Ricarica")
    });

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

    check_shield(test, seen);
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

    // Il sito non deve ricordare chi lo visita: alla prossima finestra non riceve nemmeno quello.
    test.window.click(PERMITS);
    test.window.click(PERMIT.item(3));
    test.save("permessi");
    test.window.click(CANCEL);
    test.window = open();
    test.wait("la finestra dopo", |window| window.has("Pronto."));
    test.open("negozio.prova/conto", "Non sei entrato");
    let asked = seen.with("GET https://negozio.prova/conto");
    assert!(asked.last().unwrap().ends_with(" []"), "{asked:?}");
}

/// Ciò che l'utente vieta a un sito, anche se la pagina insiste.
fn check_permits(test: &mut Test) {
    let switch = |test: &mut Test, index: u32| {
        test.window.click(PERMITS);
        test.window.click(PERMIT.item(index));
        test.window.click(CANCEL);
    };
    let refused = |test: &mut Test, y: f32, text: &'static str| {
        let top = test.window.find(PAGE).unwrap().bounds.y;
        test.window.click_at(100.0, top + y);
        test.wait(text, |window| window.has(text));
    };
    test.open("negozio.prova/schede", "Schede");
    switch(test, 1);
    refused(test, 30.0, "non ammessi 1 scheda");
    refused(test, 90.0, "non ammessi 2 schede");
    test.rest(20);
    let title = test.window.browser.title();
    assert_eq!(title, Some("Schede - NOVA Browser"));
    switch(test, 1);
    test.open("negozio.prova/scarica", "Scarica");
    switch(test, 2);
    refused(test, 25.0, "non ammessi 1 file");
    refused(test, 85.0, "non ammessi 2 file");
    assert!(!test.window.has("vuole darti"));
    switch(test, 2);

    // Il video prosegue in silenzio, e poi si risente.
    switch(test, 0);
    test.open("negozio.prova/video", "Premi sul video");
    let count = test.tapes.lock().unwrap().len();
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.window.click_at(300.0, top + 200.0);
    test.wait("suono vietato", |window| {
        window.browser.title() == Some("Suona - NOVA Browser")
    });
    let tape = Arc::clone(&test.tapes.lock().unwrap()[count]);
    let start = Instant::now();
    let is_silent = |tape: &Tape| tape.periods.iter().flatten().all(|frame| *frame == [0, 0]);
    while start.elapsed() < Duration::from_millis(1500) {
        test.rest(1);
    }
    assert!(tape.lock().unwrap().heard() > 1.0 && is_silent(&tape.lock().unwrap()));
    switch(test, 0);
    while start.elapsed() < Duration::from_millis(2500) {
        test.rest(1);
    }
    assert!(!is_silent(&tape.lock().unwrap()));
}
