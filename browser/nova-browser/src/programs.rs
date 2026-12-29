//! I programmi con cui il motore disegna, da una finestra all'altra. Prepararli richiede secondi, e intanto le pagine si
//! fermano.
//!
//! Sono codice, che il motore successivo esegue: si conservano solo se quello che li dà non ha ancora aperto nessuna pagina. Un
//! sito che lo inganna non può quindi lasciarvi nulla.

use nova_engine_client::{Command, MAX_PART, MAX_PROGRAMS};

use crate::safe::{PROGRAMS, Safe};

#[derive(Default)]
pub(crate) struct Programs {
    arriving: Vec<u8>,
    /// Il motore ha aperto una pagina.
    is_used: bool,
}

impl Programs {
    /// Un motore è appena partito: ciò che gli va mandato, prima di tutto il resto.
    pub(crate) fn begin(&mut self, safe: Option<&mut Safe>) -> Vec<Command> {
        *self = Self::default();
        let Some(data) = safe.and_then(|safe| safe.read(&PROGRAMS)) else {
            return Vec::new();
        };
        let parts = data.chunks(MAX_PART).map(Vec::from);
        parts.chain([Vec::new()]).map(Command::Programs).collect()
    }

    /// Da adesso il motore può essere stato ingannato.
    pub(crate) fn open(&mut self) {
        self.is_used = true;
        self.arriving = Vec::new();
    }

    pub(crate) fn receive(&mut self, part: &[u8], safe: Option<&mut Safe>) {
        if self.is_used {
            return;
        }
        if !part.is_empty() {
            if self.arriving.len() + part.len() <= MAX_PROGRAMS {
                self.arriving.extend(part);
            }
            return;
        }
        let data = std::mem::take(&mut self.arriving);
        // Senza, il prossimo motore li prepara di nuovo.
        match safe.map(|safe| safe.write(&PROGRAMS, &data)) {
            Some(Ok(())) => println!("Programmi del motore conservati"),
            Some(Err(error)) => eprintln!("programmi del motore non conservati: {error}"),
            None => {}
        }
    }
}
