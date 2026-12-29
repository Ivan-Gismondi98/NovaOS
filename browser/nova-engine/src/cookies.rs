//! Manda al browser i cookie quando cambiano: il motore non ha un posto dove conservarli.

use std::io;
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Duration;

use net::nova;
use nova_engine_protocol::{Event, MAX_COOKIES};

use crate::output::Output;

/// Una pagina ne cambia molti insieme: si mandano una volta sola.
const DELAY: Duration = Duration::from_millis(500);
const STACK: usize = 128 << 10;

pub(crate) fn watch(output: Output) -> io::Result<()> {
    let (sender, changes) = sync_channel(1);
    // Pieno vuol dire che il thread deve ancora guardare: vedrà anche questo cambiamento.
    nova::set_cookies_changed(Box::new(move || drop(sender.try_send(()))));
    thread::Builder::new().stack_size(STACK).spawn(move || {
        while changes.recv().is_ok() {
            thread::sleep(DELAY);
            let _ = changes.try_recv();
            let (lasting, passing) = nova::cookies(MAX_COOKIES);
            output.send(&Event::Cookies { lasting, passing });
        }
    })?;
    Ok(())
}
