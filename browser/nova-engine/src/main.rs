//! Motore di NOVA Browser: Servo, senza finestra.
//!
//! È un programma per Linux, che NOVA OS esegue con il proprio traduttore in un processo senza rete, documenti né
//! servizi. Riceve i comandi del browser dall'ingresso e risponde sull'uscita, come descritto in
//! `browser/nova-engine-protocol`. Le immagini vanno nella memoria condivisa. Le connessioni le apre, le cifra e le controlla
//! il browser: qui arriva solo ciò che vi passa.
//!
//! Servo e le sue librerie C e C++ possono contenere errori: qui dentro non c'è nulla di cui il browser si fidi.

mod cookies;
mod downloads;
mod drawing;
mod film;
mod find;
mod fonts;
mod input;
mod language;
mod media;
mod network;
mod output;
mod pace;
mod page;
mod programs;
mod questions;
mod readying;
mod resources;

use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::path::Path;
use std::process;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use mozjs::context::JSContext;
use mozjs::gc::HandleObject;
use net::nova;
use nova_engine_protocol::{
    Button, Command, Event, FIRST_TAB, Fault, MAX_HOST, MAX_SITES, MEMORY, Site, Traces, receive,
};
use nova_web_shield::Rules;
use servo::{
    EventLoopWaker, Preferences, Servo, ServoBuilder, StorageType, UserContentManager, UserScript,
    WebView, WebViewBuilder,
};

use downloads::Downloads;
use drawing::Canvas;
use network::Network;
use output::Output;
use page::{Opened, PAUSE, Page, Shared};
use readying::Readying;

/// Byte dello stack del thread che legge i comandi.
const STACK: usize = 128 << 10;

/// Ciò che le pagine conservano per sé, oltre ai cookie.
const DATA: StorageType = StorageType::Local.union(StorageType::Session);

/// Le funzioni che i siti danno per scontate e che Servo 0.9 non ha: animazioni e lavori a tempo perso.
const MISSING: &str = include_str!("mancanze.js");

/// I film che la pagina consegna a tratti, come fa YouTube.
const FILM: &str = include_str!("film.js");

/// Servo 0.9 mostra una notifica solo quando arriva una sua immagine: chi non ne ha ne riceve una vuota, che non si vede.
const NOTIFICATIONS: &str = r#"
if (self.Notification) {
  const empty = "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
  self.Notification = new Proxy(self.Notification, {
    construct(target, [title, options], other) {
      const given = Object(options);
      const own = given.icon || given.image || given.badge ? given : { ...given, icon: empty };
      return Reflect.construct(target, [title, own], other === self.Notification ? target : other);
    },
  });
}
"#;

/// Se non ne ha ancora, il browser aspetta i programmi con cui si disegna prima di chiedere una pagina: dopo non potrebbe più
/// conservarli. Su un computer lento non per sempre.
const LONGEST_READYING: Duration = Duration::from_secs(10);

/// Che cosa risveglia il thread principale.
enum Signal {
    Command(Command),
    /// Servo ha qualcosa da fare.
    Work,
}

#[derive(Clone)]
struct Waker(Sender<Signal>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        // Senza il thread principale il programma sta finendo.
        let _ = self.0.send(Signal::Work);
    }
}

/// L'uscita, riservata ai messaggi: ciò che le librerie scrivono finisce tra gli errori.
fn take_output() -> io::Result<File> {
    // SAFETY: cambia solo i descrittori di questo programma, prima che qualcun altro li usi. `own` è nuovo, e da qui
    // appartiene al file.
    unsafe {
        let own = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3);
        if own < 0 || libc::dup2(2, 1) < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(own))
    }
}

/// Finisce subito. Chiudere Servo richiede tempo, e non c'è nulla da conservare.
fn leave(code: i32) -> ! {
    // SAFETY: non torna, e nessun distruttore deve essere eseguito.
    unsafe { libc::_exit(code) }
}

fn read_commands(sender: &Sender<Signal>, network: &Network, downloads: &Downloads) {
    let mut input = io::stdin().lock();
    loop {
        match receive(&mut input) {
            // Non passa dal thread principale, che può essere occupato con la pagina.
            Ok(Command::Link(connection, reply)) => network.receive(connection, reply),
            // Servono prima del primo disegno.
            Ok(Command::Programs(part)) => programs::receive(&part),
            Ok(Command::Heard(sound, count)) => media::hear(sound, count),
            Ok(Command::Download(number, is_wanted)) => downloads.answer(number, is_wanted),
            Ok(command) => {
                let _ = sender.send(Signal::Command(command));
            }
            // Il browser ha finito.
            Err(Fault::Closed) => leave(0),
            Err(fault) => {
                eprintln!("comando non leggibile: {fault:?}");
                leave(1);
            }
        }
    }
}

/// Per [`Command::Rest`].
const QUIET: &str = "for (const media of document.querySelectorAll('audio, video')) media.pause();";

fn preferences() -> Preferences {
    let mut preferences = Preferences::default();
    // Meno thread: ogni pagina ne avvia altri, e il numero di quelli di un processo è limitato.
    preferences.layout_threads = 2;
    preferences.thread_pool_workers_max = 2;
    preferences.thread_pool_async_runtime_workers_max = 2;
    preferences.thread_pool_webrender_workers_max = 2;
    // Le pagine da cui si è passati tengono memoria e thread: le più lontane si ricaricano tornando indietro.
    preferences.session_history_max_length = 2;
    // JavaScript senza codice generato durante l'esecuzione, che un attacco può sfruttare.
    preferences.js_disable_jit = true;
    // La lingua dei testi del motore, che i siti ricevono con ogni richiesta.
    preferences.intl_locale_override = "it-IT".into();
    // Ogni sito deve chiedere il permesso: vedere `Page::request_permission`.
    preferences.dom_notification_enabled = true;
    // Servo le ha, ma spente. I siti di oggi le danno per scontate: senza la prima, molte pagine restano vuote.
    preferences.dom_intersection_observer_enabled = true;
    preferences.dom_adoptedstylesheet_enabled = true;
    preferences.dom_fontface_enabled = true;
    preferences.dom_visual_viewport_enabled = true;
    preferences.dom_composition_event_enabled = true;
    preferences.layout_css_aspect_ratio_enabled = true;
    preferences.layout_css_font_variations_enabled = true;
    // I numeri con cui WebRender riconosce le immagini si chiedono a gruppi, uno alla volta, passando dalla pagina. Con 10,
    // il valore di Servo, le ultime icone di un sito pieno di foto aspettavano molti secondi.
    preferences.image_key_batch_size = 256;
    preferences.layout_css_backdrop_filter_enabled = true;
    preferences.dom_exec_command_enabled = true;
    preferences.dom_offscreen_canvas_enabled = true;
    preferences.dom_permissions_enabled = true;
    preferences.dom_storage_manager_api_enabled = true;
    preferences
}

fn main() {
    // Un errore in un thread di Servo non deve lasciare un motore che non risponde più.
    if let Err(error) = run() {
        eprintln!("motore non avviato: {error}");
        process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Su Linux, per le prove, la memoria delle immagini è un file qualsiasi.
    let memory = env::args_os().nth(1).unwrap_or_else(|| MEMORY.into());
    let output = Output::new(take_output()?);
    let network = Network::new(output.clone());
    let downloads = Downloads::new(output.clone());
    let answers = downloads.clone();
    let (sender, signals) = channel();
    let commands = sender.clone();
    thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || read_commands(&commands, &network, &answers))?;
    // La prima dimensione arriva prima di tutto il resto.
    let Ok(Signal::Command(Command::Resize(size))) = signals.recv() else {
        return Err("manca la dimensione della pagina".into());
    };
    cookies::watch(output.clone())?;
    // Su Linux, per le prove, l'elenco manca.
    let _ = fonts::prepare();
    let canvas = Canvas::new(Path::new(&memory), size)?;
    if let Err(reason) = programs::connect() {
        eprintln!("{reason}");
    }
    // Il primo che si presenta resta: Servo ha solo il proprio, che non riproduce nulla.
    media::prepare(output.clone());
    let servo = ServoBuilder::default()
        .preferences(preferences())
        .event_loop_waker(Box::new(Waker(sender)))
        .build();
    let shared = Shared::new(output);
    // Le richieste che non sono di una scheda.
    servo.set_delegate(Rc::new(Page::new(FIRST_TAB, false, shared.clone())));
    let scripts = Rc::new(UserContentManager::new(&servo));
    let _ = script::nova::PREPARE.set(prepare_page);
    let _ = script::nova::PREPARE_WORKER.set(prepare_worker);
    // Prima degli altri: prende le funzioni preparate da `film.rs`.
    scripts.add_script(Rc::new(UserScript::from(FILM)));
    scripts.add_script(Rc::new(UserScript::from(NOTIFICATIONS)));
    scripts.add_script(Rc::new(UserScript::from(MISSING)));
    let readying = Readying::begin(&servo, &canvas);
    let tabs = Tabs {
        servo,
        canvas,
        shared,
        downloads,
        open: BTreeMap::new(),
        target: FIRST_TAB,
        shown: FIRST_TAB,
        is_pressed: false,
        scripts,
        script: None,
        readying,
        latest: Some(Instant::now() + LONGEST_READYING),
    };
    tabs.work(&signals);
    Ok(())
}

/// Le schede con una pagina. Le altre le conosce solo il browser.
struct Tabs {
    servo: Servo,
    canvas: Canvas,
    shared: Rc<Shared>,
    downloads: Downloads,
    open: BTreeMap<u32, (WebView, Rc<Page>)>,
    /// A chi si riferiscono i comandi.
    target: u32,
    /// Quella che si vede.
    shown: u32,
    /// Il pulsante principale è premuto.
    is_pressed: bool,
    scripts: Rc<UserContentManager>,
    /// Vedere [`Tabs::trust`].
    script: Option<Rc<UserScript>>,
    /// Finché l'utente non apre una pagina.
    readying: Option<Readying>,
    /// Quando dire comunque di essere pronti. Assente dopo averlo detto.
    latest: Option<Instant>,
}

impl Tabs {
    /// Da qui il browser chiede le pagine.
    fn announce(&mut self) {
        if self.latest.take().is_some() {
            self.shared.send(&Event::Ready);
        }
    }

    fn insist(&self) {
        for (view, page) in self.open.values() {
            page.insist(view);
        }
    }

    fn work(mut self, signals: &Receiver<Signal>) {
        loop {
            let is_waiting = self.open.values().any(|(_, page)| page.is_waiting());
            let first = if let Some(latest) = self.latest {
                signals.recv_timeout(latest.saturating_duration_since(Instant::now()))
            } else if is_waiting {
                signals.recv_timeout(PAUSE)
            } else {
                signals.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let first = match first {
                Ok(first) => first,
                Err(RecvTimeoutError::Timeout) if self.latest.is_some() => {
                    self.announce();
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.insist();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // Più risvegli insieme valgono come uno.
            for signal in std::iter::once(first).chain(signals.try_iter()) {
                if let Signal::Command(command) = signal {
                    self.perform(command);
                }
            }
            self.servo.spin_event_loop();
            // Una pagina che si muove di continuo risveglia il motore prima che l'attesa finisca. Va dopo aver sentito Servo:
            // la pagina può essere già partita, e chiederla di nuovo la farebbe ricominciare.
            self.insist();
            let opened = self.shared.opened.take();
            for Opened { page, request } in opened {
                self.add(request.builder(self.canvas.context()), page);
            }
            if self.readying.is_some() && !self.open.is_empty()
                || self
                    .readying
                    .as_mut()
                    .is_some_and(|readying| !readying.work())
            {
                self.readying = None;
                if self.open.is_empty() {
                    programs::hand_over(&self.shared.output);
                }
                self.announce();
            }
            if self.latest.is_some() && programs::are_known() {
                self.announce();
            }
            let Some((view, page)) = self.open.get(&self.shown) else {
                continue;
            };
            if let Some(point) = page.take_repeat() {
                input::forward(&Command::Press(Button::Primary, point), view);
                if !self.is_pressed {
                    input::forward(&Command::Release(Button::Primary, point), view);
                }
            }
            if let Some(size) = self.canvas.draw(view, page) {
                page.send(&Event::Image(size));
            }
        }
    }

    fn add(&mut self, builder: WebViewBuilder, page: Rc<Page>) {
        let view = builder
            .delegate(page.clone())
            .clipboard_delegate(page.clone())
            .hidpi_scale_factor(self.canvas.scale())
            .user_content_manager(self.scripts.clone())
            .build();
        let tab = page.tab;
        self.downloads.set_tab(view.id(), tab);
        if tab == self.shown {
            self.reveal(&view, &page);
        } else {
            view.hide();
        }
        self.open.insert(tab, (view, page));
    }

    fn reveal(&self, view: &WebView, page: &Page) {
        self.canvas.adopt(view);
        view.show();
        view.set_focused(true);
        page.renew();
    }

    fn show(&mut self, tab: u32) {
        let old = std::mem::replace(&mut self.shown, tab);
        if old == tab {
            return;
        }
        if let Some((view, _)) = self.open.get(&old) {
            view.set_focused(false);
            view.hide();
        }
        if let Some((view, page)) = self.open.get(&tab) {
            self.reveal(view, page);
        }
    }

    fn close(&mut self, tab: u32) {
        if let Some((view, _)) = self.open.remove(&tab) {
            nova::forget(view.id());
            self.downloads.forget_tab(view.id());
            let count = &self.shared.count;
            count.set(count.get().saturating_sub(1));
        }
    }

    /// `is_linked`: il collegamento premuto era nella pagina di un altro sito.
    fn load(&mut self, address: &str, is_linked: bool) {
        let tab = self.target;
        if let Some((view, page)) = self.open.get(&tab) {
            if let Some(address) = page.parse(address) {
                nova::set_linked(view.id(), is_linked);
                page.open(view, address);
            }
            return;
        }
        // Senza un indirizzo Servo aprirebbe una pagina vuota, che resterebbe nella cronologia.
        let page = Rc::new(Page::new(tab, false, self.shared.clone()));
        if let Some(address) = page.parse(address) {
            self.shared.count.set(self.shared.count.get() + 1);
            let builder = WebViewBuilder::new(&self.servo, self.canvas.context());
            self.add(builder.url(address), page);
            // In tempo: la pagina non parte finché questo thread non la lascia passare. Vedere `Page::visit`.
            if let Some((view, _)) = self.open.get(&tab) {
                nova::set_linked(view.id(), is_linked);
            }
        }
    }

    /// Servo dimentica i permessi a ogni pagina: quelle di questi siti li chiedono di nuovo appena aperte, e li ricevono
    /// senza domande.
    fn trust(&mut self, sites: Vec<String>) {
        if let Some(script) = self.script.take() {
            self.scripts.remove_script(script);
        }
        if !sites.is_empty() {
            // I nomi vengono dagli indirizzi, ma nessuno deve poter diventare una parte del programma.
            let is_name = |site: &&String| {
                let mut letters = site.chars();
                letters.all(|letter| letter.is_ascii_alphanumeric() || ".-_".contains(letter))
            };
            let names: Vec<_> = sites
                .iter()
                .filter(is_name)
                .map(|site| format!("\"{site}\""))
                .collect();
            let script = Rc::new(UserScript::from(format!(
                "if (self === top && location.protocol === \"https:\" && [{}].includes(location.hostname) \
                 && self.Notification) Notification.requestPermission();",
                names.join(",")
            )));
            self.scripts.add_script(script.clone());
            self.script = Some(script);
        }
        *self.shared.trusted.borrow_mut() = sites.into_iter().collect();
    }

    fn sites(&self) -> Event {
        let sites = self.servo.site_data_manager().site_data(StorageType::all());
        let sites = sites.into_iter().take(MAX_SITES).map(|site| {
            let kinds = site.storage_types();
            Site {
                name: page::shorten(site.name(), MAX_HOST),
                has_cookies: kinds.contains(StorageType::Cookies),
                has_data: kinds.intersects(DATA),
            }
        });
        Event::Sites(sites.collect())
    }

    fn forget(&self, site: Option<&str>, traces: Traces) {
        let manager = self.servo.site_data_manager();
        let mut kinds = StorageType::empty();
        kinds.set(StorageType::Cookies, traces.cookies);
        kinds.set(DATA, traces.data);
        if let Some(site) = site {
            manager.clear_site_data(&[site], kinds);
        } else {
            let sites = manager.site_data(kinds);
            let names: Vec<_> = sites.iter().map(|site| site.name()).collect();
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            manager.clear_site_data(&names, kinds);
            if traces.cookies {
                manager.clear_cookies(None);
            }
        }
        if traces.copies {
            self.servo.network_manager().clear_cache();
        }
    }

    fn perform(&mut self, command: Command) {
        match &command {
            Command::Press(Button::Primary, point) => {
                self.is_pressed = true;
                if let Some((_, page)) = self.open.get(&self.target) {
                    page.press(*point);
                }
            }
            Command::Release(Button::Primary, _) => self.is_pressed = false,
            _ => {}
        }
        // Le dimensioni sono quelle della scheda che si vede.
        let shown = self.open.get(&self.shown).map(|(view, _)| view);
        match command {
            Command::Tab(tab) => self.target = tab,
            Command::Sites => self.shared.send(&self.sites()),
            Command::Forget(site, traces) => self.forget(site.as_deref(), traces),
            Command::Trust(sites) => self.trust(sites),
            Command::Shield { kinds, allowed } => {
                *self.shared.rules.borrow_mut() = Rules {
                    kinds,
                    allowed: allowed.into_iter().collect(),
                };
            }
            Command::Restore(cookies) => nova::restore_cookies(&cookies),
            Command::Show(tab) => self.show(tab),
            Command::Close(tab) => self.close(tab),
            Command::Open(address) => self.load(&address, false),
            Command::Follow(address) => self.load(&address, true),
            Command::Cookies(site, cookies) => cookies::replace(&site, &cookies),
            Command::Resize(size) => self.canvas.resize(shown, size),
            Command::Scale(percent) => self.canvas.rescale(shown, percent),
            Command::Answer(number, answer) => self.shared.answer(number, answer),
            Command::Taken => self.canvas.release(),
            Command::Ping(number) => self.shared.send(&Event::Alive(number)),
            Command::Respond {
                request,
                status,
                headers,
            } => self.shared.resources().respond(request, status, headers),
            Command::Part(request, data) => self.shared.resources().part(request, data),
            Command::Complete(request) => self.shared.resources().complete(request),
            Command::Refuse(request) => self.shared.resources().refuse(request),
            Command::Go(request) => self.shared.resources().go(request),
            // Dopo i comandi già arrivati, che possono aver rimesso dei cookie.
            Command::Finish => {
                cookies::tell_last(&self.shared.output);
                leave(0);
            }
            // Vedere `read_commands`.
            Command::Link(..) | Command::Download(..) | Command::Programs(_) => {}
            _ => {
                if let Some((view, page)) = self.open.get(&self.target) {
                    act(command, view, page);
                }
            }
        }
    }
}

/// Un'azione sulla pagina di una scheda.
fn act(command: Command, view: &WebView, page: &Rc<Page>) {
    match command {
        Command::Back if view.can_go_back() => {
            page.returning.set(true);
            view.go_back(1);
        }
        Command::Forward if view.can_go_forward() => {
            page.returning.set(true);
            view.go_forward(1);
        }
        Command::Back | Command::Forward => {}
        Command::Reload => view.reload(),
        Command::Rest => view.evaluate_javascript(QUIET, |_| {}),
        Command::Zoom(percent) => view.set_page_zoom(f32::from(percent) / 100.0),
        Command::Paste(text) => input::paste(text, view, page),
        Command::Find(text, step) => find::find(&text, step, view, page),
        _ => {
            if matches!(
                command,
                Command::Press(..) | Command::Release(..) | Command::KeyDown(..)
            ) {
                page.act();
            }
            input::forward(&command, view);
        }
    }
}

/// Ciò che si aggiunge a una pagina prima dei suoi programmi.
fn prepare_page(cx: &mut JSContext, global: HandleObject) {
    film::define(cx, global);
    prepare_worker(cx, global);
}

/// Ciò che si aggiunge anche ai programmi in secondo piano.
fn prepare_worker(cx: &mut JSContext, global: HandleObject) {
    language::define(cx);
    if !nova_wasm::define(cx, global, script::nova::is_wasm_allowed) {
        eprintln!("WebAssembly non disponibile in una pagina");
    }
}
