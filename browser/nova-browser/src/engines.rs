//! Quale motore mostra quale sito. Un sito che riuscisse a controllare il proprio motore non trova lì le pagine e i cookie degli
//! altri. Vedere `docs/decisions/0371-un-motore-per-ogni-sito.md`.
//!
//! Ogni scheda ricorda le pagine lasciate negli altri motori, per tornare indietro. Quando i motori sono troppi si chiude
//! quello che non si usa da più tempo, e le sue pagine si ricaricano se servono ancora.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem;
use std::time::Instant;

use nova_browser_network::{Reason, Server};
use nova_engine_client::{Command, FIRST_TAB, OWN_TABS, Site};

use crate::address::site;
use crate::browser::{Browser, Motor, Notice, Page, Shown, Tab};
use crate::permits::Permit;
use crate::programs::Programs;

/// Memoria da cui conviene avviare un motore in più: ne usa circa la metà per un sito comune.
const ENOUGH: u64 = 1 << 30;
/// Ogni motore occupa anche circa 40 thread, e di più mentre cambia pagina: l'applicazione ne ha 384, vedere
/// `userland/nova-launcher`.
const MOST: u64 = 5;
/// Pagine lasciate in altri motori, per ogni scheda e per ogni verso.
const MAX_VIEWS: usize = 6;
/// Una scheda che non c'è: il motore non mostra nulla.
const NOTHING: u32 = u32::MAX;

/// Quanti motori tenere, con questa memoria.
#[must_use]
pub fn engines_for(memory: u64) -> usize {
    (memory / ENOUGH).clamp(1, MOST) as usize
}

/// Per quale sito lavora un motore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Duty {
    /// Per tutti: è il solo.
    Everything,
    /// Ancora per nessuno.
    Free,
    Site(String),
}

/// Un motore, o il posto di uno che non c'è.
pub(crate) struct Running {
    pub(crate) number: u32,
    pub(crate) duty: Duty,
    pub(crate) motor: Option<Box<dyn Motor>>,
    /// Il motore ha detto di essere pronto.
    pub(crate) is_ready: bool,
    /// Restano messaggi da leggere, e nessuno avviserà di nuovo.
    pub(crate) has_more: bool,
    /// Perché il motore non c'è. Non se ne avvia un altro finché l'utente non vuole una pagina.
    pub(crate) failure: Option<&'static str>,
    /// Scheda a cui il motore riferisce i comandi, quella di cui parla e quella che mostra, con i suoi numeri.
    pub(crate) target: u32,
    pub(crate) heard: u32,
    shown: u32,
    /// Server con cui questo motore ha avuto una connessione verificata, e quelli irraggiungibili.
    pub(crate) verified: HashSet<Server>,
    pub(crate) failures: HashMap<Server, Reason>,
    /// Pagina non arrivata di cui il motore non ha ancora detto quale scheda la attende. Le due notizie vengono da thread
    /// diversi, e questa può arrivare per prima.
    pub(crate) unclaimed: Option<(String, Instant)>,
    /// Momenti da scrivere nel registro: l'avvio del motore, finché non mostra una pagina.
    pub(crate) started: Option<Instant>,
    pub(crate) opened_first: Option<Instant>,
    /// Risorse a cui non si è ancora risposto.
    pub(crate) requests: HashSet<u32>,
    pub(crate) programs: Programs,
    /// Siti che hanno salvato qualcosa, l'ultima volta che il motore li ha elencati.
    pub(crate) sites: Vec<Site>,
    /// Siti di cui ha i cookie, e quanti comandi deve aver eseguito prima che i suoi valgano.
    granted: BTreeMap<String, u32>,
    /// Comandi con dei cookie mandati finora.
    told: u32,
    /// Più alto è, più di recente è servito.
    used: u64,
}

impl Running {
    pub(crate) fn new(number: u32, duty: Duty) -> Self {
        Self {
            number,
            duty,
            motor: None,
            is_ready: false,
            has_more: false,
            failure: None,
            target: FIRST_TAB,
            heard: FIRST_TAB,
            shown: FIRST_TAB,
            verified: HashSet::new(),
            failures: HashMap::new(),
            unclaimed: None,
            started: None,
            opened_first: None,
            requests: HashSet::new(),
            programs: Programs::default(),
            sites: Vec::new(),
            granted: BTreeMap::new(),
            told: 0,
            used: 0,
        }
    }

    /// Il motore non c'è più, e non se ne avvia un altro finché non serve.
    pub(crate) fn stop(&mut self, reason: &'static str) {
        let duty = match self.duty {
            Duty::Everything => Duty::Everything,
            _ => Duty::Free,
        };
        *self = Self {
            failure: Some(reason),
            ..Self::new(self.number, duty)
        };
    }
}

/// Una pagina di una scheda rimasta in un altro motore.
pub(crate) struct View {
    /// Assente se il motore si è chiuso: resta l'indirizzo.
    engine: Option<u32>,
    inner: u32,
    page: Page,
    told_zoom: Option<u16>,
}

impl Browser {
    /// Tiene fino a questo numero di motori, uno per ogni sito, se l'utente non ha scelto altro. Con uno solo i siti stanno
    /// insieme. Va dopo [`Self::with_choices`].
    #[must_use]
    pub fn with_engines(mut self, most: usize) -> Self {
        self.can_isolate = most > 1;
        if self.can_isolate && self.choices.isolates() {
            self.most_engines = most;
            self.engine.duty = Duty::Free;
            self.tab.engine = None;
        }
        self
    }

    pub(crate) fn can_isolate(&self) -> bool {
        self.can_isolate
    }

    pub(crate) fn is_isolated(&self) -> bool {
        self.most_engines > 1
    }

    /// Rende corrente un motore. Falso se non c'è.
    pub(crate) fn board(&mut self, number: u32) -> bool {
        if self.engine.number == number {
            return true;
        }
        let other = self.engines.iter_mut().find(|one| one.number == number);
        other
            .map(|other| mem::swap(other, &mut self.engine))
            .is_some()
    }

    /// Torna al motore della scheda corrente.
    pub(crate) fn board_own(&mut self) {
        if let Some(number) = self.tab.engine {
            self.board(number);
        }
    }

    /// Il motore corrente è quello della scheda corrente.
    pub(crate) fn has_engine(&self) -> bool {
        self.tab.engine == Some(self.engine.number)
    }

    pub(crate) fn all_engines(&self) -> impl Iterator<Item = &Running> {
        std::iter::once(&self.engine).chain(&self.engines)
    }

    /// Esegue qualcosa per ogni motore.
    pub(crate) fn with_each_engine(&mut self, mut work: impl FnMut(&mut Self)) {
        let current = self.engine.number;
        let numbers: Vec<_> = self.all_engines().map(|one| one.number).collect();
        for number in numbers {
            if self.board(number) {
                work(self);
            }
        }
        self.board(current);
    }

    pub(crate) fn tell_all(&mut self, command: &Command) {
        self.with_each_engine(|browser| browser.send(command.clone()));
    }

    /// Esegue qualcosa per ogni scheda del motore corrente.
    pub(crate) fn everywhere_here(&mut self, mut work: impl FnMut(&mut Self)) {
        let engine = self.engine.number;
        self.everywhere(|browser| {
            if browser.tab.engine == Some(engine) {
                work(browser);
            }
        });
    }

    /// La scheda che ora mostra questa pagina del motore corrente. Assente se l'ha lasciata, o se è chiusa.
    pub(crate) fn owner(&self, inner: u32) -> Option<u32> {
        let engine = Some(self.engine.number);
        let mut tabs = self.tabs();
        let tab = tabs.find(|tab| tab.engine == engine && tab.inner == inner);
        tab.map(|tab| tab.number)
    }

    /// Dice al motore corrente se la sua pagina della scheda corrente si vede.
    pub(crate) fn reveal(&mut self) {
        if !self.has_engine() {
            return;
        }
        let inner = self.tab.inner;
        let wanted = if self.tab.number == self.visible {
            inner
        } else if self.engine.shown == inner {
            NOTHING
        } else {
            self.engine.shown
        };
        self.show_inner(wanted);
    }

    /// La scheda corrente non si vede più, e un'altra può essere di un altro motore.
    pub(crate) fn conceal(&mut self) {
        if self.is_isolated() && self.has_engine() {
            self.show_inner(NOTHING);
        }
    }

    fn show_inner(&mut self, inner: u32) {
        if self.engine.motor.is_some() && self.engine.shown != inner {
            self.engine.shown = inner;
            self.send(Command::Show(inner));
        }
    }

    /// Mette da parte la pagina della scheda corrente, che resta nel suo motore. Se non ne ha una, la chiude.
    fn park(&mut self) -> Option<View> {
        let address = &self.tab.page.address;
        // Di un sito mai arrivato il motore ha solo un avviso suo: tornandoci si vedrebbe quello.
        let is_lost = matches!(&self.tab.shown, Shown::Notice(Notice::Lost(lost, _)) if lost == address)
            && !self.tab.page.has_back;
        let is_page = !["", "about:blank"].contains(&address.as_str()) && !is_lost;
        let picture = self.tab.page.picture.take();
        let page = mem::take(&mut self.tab.page);
        let engine = self.tab.engine.filter(|_| self.has_engine());
        // Quella di prima si vede finché non arriva la successiva.
        self.tab.page.picture = picture;
        if is_page {
            self.send(Command::Leave);
            self.send(Command::Rest);
        } else if engine.is_some() {
            self.send(Command::Close(self.tab.inner));
        }
        if engine.is_some() && self.engine.shown == self.tab.inner {
            self.show_inner(NOTHING);
        }
        let told_zoom = self.tab.told_zoom.take();
        self.tab.engine = None;
        self.tab.is_drawn = false;
        self.tab.remembered = None;
        (self.tab.visit, self.tab.arrived, self.tab.opened) = (None, None, None);
        is_page.then_some(View {
            engine,
            inner: self.tab.inner,
            page,
            told_zoom,
        })
    }

    /// Conserva una pagina lasciata, tra quelle prima o dopo. La più lontana si perde.
    fn keep_view(&mut self, view: Option<View>, is_before: bool) {
        let Some(view) = view else {
            return;
        };
        let views = if is_before {
            &mut self.tab.behind
        } else {
            &mut self.tab.ahead
        };
        views.push(view);
        if views.len() > MAX_VIEWS {
            let old = views.remove(0);
            self.close_view(&old);
        }
    }

    fn close_view(&mut self, view: &View) {
        let current = self.engine.number;
        if let Some(engine) = view.engine
            && self.board(engine)
        {
            self.send(Command::Close(view.inner));
            self.board(current);
        }
    }

    /// Dopo una pagina nuova non si può più andare avanti.
    pub(crate) fn forget_ahead(&mut self) {
        for view in mem::take(&mut self.tab.ahead) {
            self.close_view(&view);
        }
    }

    /// Chiude ciò che la scheda corrente ha nei motori.
    pub(crate) fn close_views(&mut self) {
        self.forget_ahead();
        for view in mem::take(&mut self.tab.behind) {
            self.close_view(&view);
        }
        if self.has_engine() {
            self.send(Command::Close(self.tab.inner));
        }
    }

    /// Torna alla pagina lasciata per ultima in un altro motore, o alla successiva. Falso se non ce n'è.
    pub(crate) fn change_view(&mut self, is_back: bool) -> bool {
        let views = if is_back {
            &mut self.tab.behind
        } else {
            &mut self.tab.ahead
        };
        let Some(view) = views.pop() else {
            return false;
        };
        self.forget_questions();
        let old = self.park();
        self.keep_view(old, !is_back);
        self.tab.page.picture = None;
        (self.tab.is_loading, self.tab.waiting) = (false, None);
        (self.tab.asked, self.tab.is_muted) = (0, false);
        if view.engine.is_some_and(|engine| self.board(engine)) {
            self.enter(view);
            self.show(Shown::Page);
        } else {
            // L'indirizzo è già stato aperto una volta, ma può essere diventato sospetto.
            let (behind, ahead) = (
                mem::take(&mut self.tab.behind),
                mem::take(&mut self.tab.ahead),
            );
            self.open_page(view.page.address);
            self.tab.behind.splice(..0, behind);
            self.tab.ahead.splice(..0, ahead);
        }
        true
    }

    /// Riprende una pagina rimasta nel motore corrente.
    fn enter(&mut self, view: View) {
        let picture = self.tab.page.picture.take();
        self.tab.engine = Some(self.engine.number);
        self.tab.inner = view.inner;
        self.tab.told_zoom = view.told_zoom;
        self.tab.page = view.page;
        self.tab.page.picture = picture;
        self.tab.is_drawn = true;
        self.tab.remembered = Some(self.tab.page.address.clone());
        self.use_engine();
        self.reveal();
        self.tell_zoom();
    }

    fn use_engine(&mut self) {
        self.uses += 1;
        self.engine.used = self.uses;
    }

    /// Dice al motore corrente se il suo sito si può sentire.
    pub(crate) fn silence(&mut self) {
        if let Duty::Site(site) = &self.engine.duty {
            let is_silent = !self.choices.permits.allows(site, Permit::Sound);
            if let Some(motor) = &mut self.engine.motor {
                motor.set_silent(is_silent);
            }
        }
    }

    pub(crate) fn silence_engines(&mut self) {
        self.with_each_engine(Self::silence);
    }

    /// Porta la scheda corrente nel motore di questo indirizzo, se non c'è già.
    pub(crate) fn move_to(&mut self, address: &str) {
        if !self.is_isolated() {
            return;
        }
        self.board_own();
        let duty = Duty::Site(site(address));
        if self.has_engine() && self.engine.duty == duty {
            return self.use_engine();
        }
        let left = self.has_engine().then_some(self.engine.number);
        let is_again = self.tab.engine.is_none() && self.tab.page.address == address;
        let old = self.park();
        // Ricaricata dopo aver perso il suo motore: non è una pagina precedente.
        self.keep_view(old.filter(|_| !is_again), true);
        let known = self.all_engines().find(|one| one.duty == duty);
        let number = known.map(|one| one.number).unwrap_or_else(|| {
            let number = self.find_room(left);
            self.board(number);
            self.engine.duty = duty;
            self.engine.failure = None;
            self.silence();
            // Il registro del sistema non deve dire quale.
            println!("Motore riservato a un sito");
            number
        });
        self.board(number);
        // La scheda può essere già passata di lì.
        let views = &mut self.tab.behind;
        let place = views.iter().position(|view| view.engine == Some(number));
        if let Some(place) = place {
            let view = views.remove(place);
            return self.enter(view);
        }
        self.tab.engine = Some(number);
        self.tab.inner = if self.tab.number < OWN_TABS {
            self.tab.number
        } else {
            self.next_number()
        };
        self.use_engine();
        self.reveal();
        let site = site(address);
        self.grant(site);
    }

    /// Il posto per un altro motore, se serve chiudendone uno. `left` è quello che la scheda sta lasciando: se possibile resta.
    fn find_room(&mut self, left: Option<u32>) -> u32 {
        let free = |one: &&Running| one.duty == Duty::Free;
        if let Some(free) = self.all_engines().find(free) {
            return free.number;
        }
        if self.engines.len() + 1 < self.most_engines {
            return self.add_engine();
        }
        let visible = self.tabs().find(|tab| tab.number == self.visible);
        let visible = visible.and_then(|tab| tab.engine);
        let key = |one: &Running| {
            let number = Some(one.number);
            (
                number == visible,
                self.is_busy(one.number),
                number == left,
                one.used,
            )
        };
        let oldest = self.all_engines().min_by_key(|one| key(one));
        let number = oldest.map_or(self.engine.number, |one| one.number);
        self.close_engine(number);
        number
    }

    /// Una scheda mostra una sua pagina, o sta scaricando un file.
    fn is_busy(&self, number: u32) -> bool {
        let number = Some(number);
        self.downloads.engine() == number || self.tabs().any(|tab| tab.engine == number)
    }

    fn close_engine(&mut self, number: u32) {
        let current = self.engine.number;
        self.board(number);
        self.put_to_sleep();
        self.board(current);
    }

    fn add_engine(&mut self) -> u32 {
        let number = self.all_engines().map(|one| one.number).max().unwrap_or(0) + 1;
        self.engines.push(Running::new(number, Duty::Free));
        number
    }

    /// Ne prepara uno per il prossimo sito, che altrimenti lo attenderebbe. Se i posti sono finiti chiude quello che nessuna
    /// scheda usa da più tempo. Con due motori no: tornando indietro la pagina non ci sarebbe mai più.
    pub(crate) fn prepare_engine(&mut self) {
        if !self.is_isolated()
            || !self.has_engine()
            || self.tab.is_loading
            || self.all_engines().any(|one| one.duty == Duty::Free)
        {
            return;
        }
        if self.engines.len() + 1 < self.most_engines {
            self.add_engine();
            return;
        }
        let idle = |one: &&Running| !self.is_busy(one.number);
        let oldest = self.all_engines().filter(idle).min_by_key(|one| one.used);
        if let Some(number) = oldest
            .map(|one| one.number)
            .filter(|_| self.most_engines > 2)
        {
            self.close_engine(number);
            if let Some(closed) = self.engines.iter_mut().find(|one| one.number == number) {
                closed.failure = None;
            }
        }
    }

    /// La memoria del computer sta finendo: si chiudono i motori che nessuna scheda sta usando.
    pub(crate) fn close_idle_engines(&mut self) {
        let is_idle = |one: &&Running| {
            one.motor.is_some() && one.duty != Duty::Everything && !self.is_busy(one.number)
        };
        let idle = self.all_engines().filter(is_idle).map(|one| one.number);
        for number in idle.collect::<Vec<_>>() {
            self.close_engine(number);
        }
    }

    /// Chiude il motore corrente. Le schede che mostrava si ricaricano quando l'utente le sceglie.
    fn put_to_sleep(&mut self) {
        println!("Motore chiuso per fare posto");
        self.leave_engine(|browser| {
            let tab = &mut browser.tab;
            tab.is_asleep = true;
            tab.is_drawn = false;
            tab.is_loading = false;
            tab.page.picture = None;
            tab.questions.clear();
            (tab.visit, tab.arrived, tab.opened) = (None, None, None);
        });
        self.engine.stop("");
    }

    /// Il motore corrente non c'è più: nessuna scheda ne dipende.
    pub(crate) fn leave_engine(&mut self, mut work: impl FnMut(&mut Self)) {
        let engine = Some(self.engine.number);
        self.downloads.lose(self.engine.number);
        self.everywhere_here(&mut work);
        if !self.is_isolated() {
            return;
        }
        self.everywhere(|browser| {
            let tab = &mut browser.tab;
            for view in tab.behind.iter_mut().chain(&mut tab.ahead) {
                view.engine.take_if(|one| Some(*one) == engine);
            }
            tab.engine.take_if(|one| Some(*one) == engine);
        });
    }

    /// Dà al motore corrente i cookie di un sito che deve mostrare.
    pub(crate) fn grant(&mut self, site: String) {
        if !self.is_isolated() || self.engine.granted.contains_key(&site) {
            return;
        }
        self.engine.granted.insert(site.clone(), 0);
        if self.engine.is_ready {
            self.give_cookies(&site);
        }
    }

    fn give_cookies(&mut self, site: &str) {
        {
            let text = self.cookies.of(site);
            self.engine.told = self.engine.told.wrapping_add(1);
            self.send(Command::Cookies(site.into(), text));
        }
        let told = self.engine.told;
        if let Some(needed) = self.engine.granted.get_mut(site) {
            *needed = told;
        }
    }

    /// Il motore corrente è pronto.
    pub(crate) fn give_all_cookies(&mut self) {
        if self.is_isolated() {
            for site in self.engine.granted.keys().cloned().collect::<Vec<_>>() {
                self.give_cookies(&site);
            }
        } else {
            for group in self.cookies.groups() {
                self.send(Command::Restore(group));
            }
        }
    }

    /// Cookie cambiati nel motore corrente, che può dire solo quelli dei siti che mostra.
    pub(crate) fn hear_cookies(&mut self, known: u32, lasting: &str, passing: &str) {
        let is_wanted = self.choices.keeps_cookies();
        let result = if self.is_isolated() {
            let is_known = |needed: u32| known.wrapping_sub(needed) < u32::MAX / 2;
            let granted = self.engine.granted.iter();
            let sites: Vec<_> = granted
                .filter(|(_, needed)| is_known(**needed))
                .map(|(site, _)| site.clone())
                .collect();
            let changed = self.cookies.change(&sites, lasting, passing);
            let source = self.engine.number;
            self.with_each_engine(|browser| {
                for site in &changed {
                    if browser.engine.number != source
                        && browser.engine.is_ready
                        && browser.engine.granted.contains_key(site)
                    {
                        browser.give_cookies(site);
                    }
                }
            });
            if is_wanted && !changed.is_empty() {
                self.cookies.save()
            } else {
                Ok(())
            }
        } else {
            self.cookies.update(lasting, passing, is_wanted)
        };
        self.check_cookies(result);
    }

    /// I siti che hanno salvato qualcosa, in uno qualsiasi dei motori.
    pub(crate) fn join_sites(&mut self) {
        if !self.is_isolated() {
            self.sites.clone_from(&self.engine.sites);
            return;
        }
        let mut found: BTreeMap<String, Site> = BTreeMap::new();
        let kept = self.cookies.sites().map(|name| Site {
            name: name.into(),
            has_cookies: true,
            has_data: false,
        });
        let told = self.all_engines().flat_map(|one| one.sites.iter().cloned());
        for site in told.chain(kept) {
            let known = found.entry(site.name.clone()).or_insert(Site {
                has_cookies: false,
                has_data: false,
                ..site.clone()
            });
            known.has_cookies |= site.has_cookies;
            known.has_data |= site.has_data;
        }
        self.sites = found.into_values().collect();
    }

    /// Una scheda nuova, che ha un motore solo se è di tutti.
    pub(crate) fn new_tab(&self, number: u32) -> Tab {
        let mut tab = Tab::new(number);
        tab.engine = (!self.is_isolated()).then_some(self.engine.number);
        tab
    }
}
