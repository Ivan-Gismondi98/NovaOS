//! Passaggio di un'applicazione da una chiave a un'altra.
//!
//! La vecchia chiave firma quella nuova, per una sola applicazione. La dichiarazione sta nel manifesto, in una riga
//! `chiave-precedente`, e resta in ogni versione successiva: chi aveva la prima versione può passare direttamente
//! all'ultima.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use nova_app_manifest::Manifest;

use crate::{PublicKey, SecretKey};

/// Inizio del messaggio firmato: la firma non vale per altro.
const MAGIC: [u8; 8] = *b"NOVAKEY\x01";

/// Rapporto tra chi firma un pacchetto e chi ha già pubblicato la stessa applicazione su questo computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    /// Nessuno l'ha ancora pubblicata.
    New,
    /// La chiave è la stessa.
    Known,
    /// La chiave è un'altra, e quella precedente l'ha autorizzata.
    Successor,
}

fn message(name: &str, new: &PublicKey) -> Vec<u8> {
    // Il nome, di lunghezza variabile, è alla fine: due messaggi diversi non coincidono mai.
    [&MAGIC[..], &new.0, name.as_bytes()].concat()
}

/// Riga del manifesto con cui `old` cede l'applicazione `name` alla chiave `new`.
#[must_use]
pub fn hand_over(name: &str, old: &SecretKey, new: &PublicKey) -> String {
    let mut line = format!("{} = {} ", nova_app_manifest::PREVIOUS_KEY, old.public());
    for byte in old.sign(&message(name, new)) {
        // Scrivere in una stringa riesce sempre.
        let _ = write!(line, "{byte:02x}");
    }
    line
}

/// Vero se `old` ha ceduto l'applicazione a `key`, anche attraverso altre chiavi.
#[must_use]
pub fn is_successor(manifest: &Manifest, key: &PublicKey, old: &PublicKey) -> bool {
    let known = &manifest.previous_keys;
    let start = known.iter().position(|previous| previous.key == old.0);
    start.is_some_and(|start| are_valid(manifest, key, start))
}

/// Controlla le dichiarazioni a partire da questa. Ognuna riguarda la chiave della successiva, e l'ultima quella di
/// chi firma il pacchetto.
pub(crate) fn are_valid(manifest: &Manifest, key: &PublicKey, start: usize) -> bool {
    let known = &manifest.previous_keys[start..];
    let next = known.iter().skip(1).map(|previous| PublicKey(previous.key));
    let next = next.chain([*key]);
    known.iter().zip(next).all(|(previous, next)| {
        let old = PublicKey(previous.key);
        old != *key && old.verify(&message(&manifest.name, &next), &previous.signature)
    })
}
