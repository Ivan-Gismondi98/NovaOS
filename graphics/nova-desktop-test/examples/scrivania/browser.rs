//! NOVA Browser sopra a un motore eseguito qui: quello vero, preparato da `cargo nova engine`, o quello finto.

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use nova_browser::Browser;
use nova_engine_client::Local;

/// Il motore da usare. Senza, l'applicazione non si apre: è il computer con poca memoria.
pub(crate) fn engine() -> Option<PathBuf> {
    env::var_os("NOVA_MOTORE").map(PathBuf::from)
}

pub(crate) fn open(engine: PathBuf) -> Browser {
    let mut browser = Browser::new(Box::new(move |size, _| {
        Ok(Box::new(Local::start(&engine, size)?))
    }));
    // Serve solo a un motore che non risponderà mai.
    browser.set_longest_load(Duration::from_secs(5));
    browser
}
