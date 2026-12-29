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

use comune::Window;
use nova_browser::{
    CLEAR, CONFIRM, FIND_PREVIOUS, FORGET, FORGET_SITE, NEW_TAB, PAGE, RELOAD, RETRY, RETURN, SAVE,
    SETTINGS, SETTINGS_LIST, STOP, TAB, start_local,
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
    let window = Window::new(Box::new(move |size, _| {
        start_local(program.as_ref(), size, system.clone(), &[&authority])
    }));
    let mut test = Test { window, folder };
    test.wait("motore pronto", |window| window.has("Pronto."));
    let _ = &sites; look(&mut test, &addresses);
}

fn look(test: &mut Test, addresses: &[String]) {
    let begin = Instant::now();
    test.open(&addresses[0], "Griglia");
    println!("aperta {:?}", begin.elapsed());
    for (w, h) in [(1280u32, 880u32), (1908, 962)] {
        test.window.resize(w, h, 100);
        test.rest(500);
        println!("{w}x{h} {:?}", test.window.browser.title());
    }
}
