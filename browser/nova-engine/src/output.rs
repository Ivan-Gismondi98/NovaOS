//! Messaggi per il browser, da qualsiasi thread.

use std::fs::File;
use std::sync::{Arc, Mutex, PoisonError};

use nova_engine_protocol::{Event, send};

use crate::leave;

#[derive(Clone)]
pub(crate) struct Output(Arc<Mutex<File>>);

impl Output {
    pub(crate) fn new(file: File) -> Self {
        Self(Arc::new(Mutex::new(file)))
    }

    pub(crate) fn send(&self, event: &Event) {
        let mut file = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(fault) = send(event, &mut *file) {
            eprintln!("messaggio non inviato: {fault:?}");
            leave(1);
        }
    }
}
