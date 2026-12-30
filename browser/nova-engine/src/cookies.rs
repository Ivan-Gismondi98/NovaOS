//! Manda al browser i cookie quando cambiano: il motore non ha un posto dove conservarli.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Duration;

use net::nova;
use nova_engine_protocol::{Event, MAX_COOKIES};

use crate::output::Output;

/// Una pagina ne cambia molti insieme: si mandano una volta sola.
const DELAY: Duration = Duration::from_millis(500);
const STACK: usize = 128 << 10;

/// Da quando il motore è partito qualche cookie è cambiato.
static HAS_CHANGED: AtomicBool = AtomicBool::new(false);
/// Quante volte il browser ne ha sostituiti.
static KNOWN: AtomicU32 = AtomicU32::new(0);

pub(crate) fn replace(site: &str, cookies: &str) {
    nova::replace_cookies(site, cookies);
    KNOWN.fetch_add(1, Ordering::Release);
}

/// Prima di finire. Se nulla è cambiato il browser ha già quelli giusti, e qui potrebbero non esserci ancora.
pub(crate) fn tell_last(output: &Output) {
    if HAS_CHANGED.load(Ordering::Acquire) {
        tell(output);
    }
}

fn tell(output: &Output) {
    // Letto prima: chi lo riceve sa che almeno questi ci sono.
    let known = KNOWN.load(Ordering::Acquire);
    let (lasting, passing) = nova::cookies(MAX_COOKIES);
    output.send(&Event::Cookies {
        known,
        lasting,
        passing,
    });
}

pub(crate) fn watch(output: Output) -> io::Result<()> {
    let (sender, changes) = sync_channel(1);
    // Pieno vuol dire che il thread deve ancora guardare: vedrà anche questo cambiamento.
    nova::set_cookies_changed(Box::new(move || {
        HAS_CHANGED.store(true, Ordering::Release);
        drop(sender.try_send(()));
    }));
    thread::Builder::new().stack_size(STACK).spawn(move || {
        while changes.recv().is_ok() {
            thread::sleep(DELAY);
            let _ = changes.try_recv();
            tell(&output);
        }
    })?;
    Ok(())
}
