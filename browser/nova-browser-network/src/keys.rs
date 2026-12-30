//! Chiavi con cui i siti fanno nascondere il proprio nome, ricordate per un po'.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use nova_tls::HiddenName;

/// Come la durata consigliata a chi le pubblica. Se nel frattempo cambiano, il server lo dice.
const LIFETIME: Duration = Duration::from_secs(300);
/// Un sito senza chiavi può pubblicarle, e un amministratore può scegliere di cifrare i nomi.
const LIFETIME_WITHOUT: Duration = Duration::from_secs(60);
/// Oltre si ricomincia da capo: costa solo qualche domanda in più.
const MAX: usize = 256;

#[derive(Default)]
pub(crate) struct Known(HashMap<String, (Instant, Option<HiddenName>)>);

impl Known {
    /// `None` se bisogna chiedere. `Some(None)` se il sito non ne ha.
    pub(crate) fn find(&self, host: &str) -> Option<Option<HiddenName>> {
        let (since, keys) = self.0.get(host)?;
        let lifetime = if keys.is_some() {
            LIFETIME
        } else {
            LIFETIME_WITHOUT
        };
        (since.elapsed() < lifetime).then(|| keys.clone())
    }

    pub(crate) fn remember(&mut self, host: &str, keys: Option<HiddenName>) {
        if self.0.len() >= MAX {
            self.0.clear();
        }
        self.0.insert(host.to_owned(), (Instant::now(), keys));
    }
}
