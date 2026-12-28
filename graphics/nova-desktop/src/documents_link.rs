//! Cerca i documenti in un thread a parte: con molte cartelle la scrittura non deve rallentare.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

use crate::documents::{Documents, Finder};

const NOW: Option<Duration> = Some(Duration::ZERO);

pub(crate) struct DocumentsLink {
    texts: Sender<(u64, String)>,
    /// Numero dell'ultimo testo: le ricerche precedenti si fermano.
    last: Arc<AtomicU64>,
    found: Receiver<Documents>,
    /// Si legge quando c'è una risposta.
    wake: Channel,
}

impl DocumentsLink {
    pub(crate) fn start(root: PathBuf) -> Result<Self, CallError> {
        let [wake, far] = Channel::pair()?;
        let (texts, received) = channel::<(u64, String)>();
        let (sender, found) = channel();
        let last = Arc::new(AtomicU64::new(0));
        let newest = Arc::clone(&last);
        thread::spawn(move || {
            let mut finder = Finder::new(root);
            for (number, text) in received {
                if text.is_empty() {
                    // Il pannello si è chiuso, o ricomincia: nel frattempo i documenti possono cambiare.
                    finder.forget();
                }
                let mut is_wanted = || newest.load(Ordering::Relaxed) == number;
                let Some(documents) = finder.find(&text, &mut is_wanted) else {
                    continue;
                };
                if sender.send(documents).is_err() {
                    return;
                }
                // Se non entra, la scrivania ha già un avviso da leggere.
                let _ = far.send(&mut Message::default(), NOW);
            }
        });
        Ok(Self {
            texts,
            last,
            found,
            wake,
        })
    }

    /// Interrompe la ricerca precedente e ne comincia un'altra.
    pub(crate) fn find(&self, text: String) {
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        // Se il thread è finito, i documenti non si trovano e il resto funziona.
        let _ = self.texts.send((number, text));
    }

    pub(crate) fn handle(&self) -> &Handle {
        &self.wake.0
    }

    pub(crate) fn found(&self) -> Option<Documents> {
        while self.wake.receive(&mut [], NOW).is_ok() {}
        self.found.try_iter().last()
    }
}
