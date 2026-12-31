//! NOVA Browser sopra a un motore eseguito qui: quello vero, preparato da `cargo nova engine`, o quello finto.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;
use std::{env, fs, process};

use nova_browser::{Browser, KEY, Safe, no_speakers, start_local};
use nova_browser_network::{Local, Reason};
use nova_net_simulator::sites::{
    ANCIENT, BANK, CHECKED, FAKE, HOME, LISTS, NAMES, REVOKED, SHOP, Sites, TRACKER,
};
use nova_net_simulator::tls::{AUTHORITY, REFUSED};

use crate::Outcome;
use crate::services::Services;

/// La rete di questa prova, e ciò che ora impedisce di usarla.
#[derive(Default)]
struct Internet {
    local: Local,
    sites: Option<Sites>,
}

static INTERNET: OnceLock<Internet> = OnceLock::new();

/// Il motore da usare. Senza, l'applicazione non si apre: è il computer con poca memoria.
pub(crate) fn engine() -> Option<PathBuf> {
    env::var_os("NOVA_MOTORE").map(PathBuf::from)
}

/// Solo gli scenari del browser hanno il suo pacchetto.
pub(crate) fn is_installed() -> bool {
    let scenario = env::args().nth(2);
    scenario.is_some_and(|name| name.starts_with("browser"))
}

/// Da qui in poi si trovano i siti simulati, gli stessi della rete di `tools/nova-dev`. Con `has_keys` si trovano anche le
/// chiavi per nascondere i loro nomi: il sistema le chiede solo se cifra i nomi.
pub(crate) fn start_sites(has_keys: bool) -> Outcome {
    let sites = Sites::start()?;
    let mut local = Local::default();
    for name in NAMES
        .into_iter()
        .chain(REFUSED)
        .chain([ANCIENT, HOME, TRACKER, FAKE])
        .chain([REVOKED, CHECKED, LISTS])
    {
        for (port, address) in [(80, sites.plain), (443, sites.encrypted)] {
            local.servers.insert((name.into(), port), address);
        }
    }
    for name in [SHOP, BANK].into_iter().filter(|_| has_keys) {
        let keys = nova_net_simulator::sites::keys(name).unwrap_or_default();
        local.keys.insert(name.into(), keys);
    }
    let sites = Some(sites);
    let result = INTERNET.set(Internet { local, sites });
    result.map_err(|_| "rete già usata".into())
}

/// Da qui in poi si trovano i siti veri, attraverso l'intermediario di `HTTPS_PROXY`.
pub(crate) fn reach_real_sites() -> Outcome {
    let local = Local::through_proxy().ok_or("serve HTTPS_PROXY, un intermediario HTTP")?;
    let result = INTERNET.set(Internet { local, sites: None });
    result.map_err(|_| "rete già usata".into())
}

/// Scrive le visite ricevute dai siti, da confrontare con quelle della macchina virtuale.
pub(crate) fn write_visits(output: &Path) -> Outcome {
    if let Some(sites) = INTERNET.get().and_then(|internet| internet.sites.as_ref()) {
        fs::write(output.join("visite.txt"), sites.seen.all().join("\n"))?;
    }
    Ok(())
}

/// Che cosa impedisce di usare la rete, da adesso.
pub(crate) fn set_obstacle(reason: Option<Reason>) {
    let obstacle = &INTERNET.get_or_init(Internet::default).local.obstacle;
    *obstacle.lock().unwrap_or_else(PoisonError::into_inner) = reason;
}

/// Le scelte di un utente valgono finché dura la prova.
pub(crate) fn open(engine: PathBuf, is_allowed: bool, user: &str, services: Services) -> Browser {
    let file = env::temp_dir().join(format!("nova-browser-{}-{user}", process::id()));
    let own = file.with_extension("dati");
    fs::create_dir_all(&own).unwrap_or_else(|error| panic!("{error}"));
    // Come nel gestore delle applicazioni: un cambio vale dalla prossima apertura.
    let zone = services.time_zone().name();
    let mut network = INTERNET.get_or_init(Internet::default).local.clone();
    if !is_allowed {
        network.obstacle = Arc::new(Mutex::new(Some(Reason::Forbidden)));
    }
    // Nella macchina virtuale solo questa prova ha memoria per più di un motore: vedere `memory` in `tools/nova-dev`.
    let scenario = env::args().nth(2);
    let is_real = scenario.as_deref() == Some("browser-veri");
    let has_many = is_real || scenario.as_deref() == Some("browser-siti");
    let engines = if has_many { 3 } else { 1 };
    let mut browser = Browser::new(Box::new(move |size, _| {
        start_local(
            &engine,
            zone,
            size,
            network.clone(),
            // I siti veri devono bastare a sé stessi.
            if is_real { &[] } else { &[AUTHORITY] },
            no_speakers(),
        )
    }))
    .with_choices(file.clone())
    .with_engines(engines)
    .with_cookies(Safe {
        folder: own,
        key: [1; KEY].into(),
        random: Box::new(|data| {
            data.fill(0);
            Ok(())
        }),
    })
    .with_keeper(Box::new(services.clone()))
    .with_vault(Box::new(services));
    // Serve solo a un motore che non risponderà mai.
    browser.set_longest_load(Duration::from_secs(5));
    browser
}
