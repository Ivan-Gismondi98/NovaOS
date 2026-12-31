//! Consigli su risorse e sicurezza.
//!
//! Regole fisse, uguali su ogni computer: dalle stesse misure nasce sempre lo stesso consiglio, che dice da quali numeri
//! viene. Non serve un modello, e funzionano anche con l'intelligenza artificiale spenta. **Un consiglio non cambia nulla:**
//! indica dove guardare, e decide l'utente. Il crate non dipende dal sistema né dalla grafica.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod resources;
mod security;

use alloc::string::String;

pub use resources::{Level, Program, Resources, Sample};
pub use security::{Operation, Outcome, Protections, security};

/// Quanto conviene occuparsene. Dal più importante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weight {
    /// Si può perdere qualcosa, o qualcuno prova a entrare.
    Now,
    /// Migliorerebbe ciò che l'utente sta facendo.
    Useful,
    /// Vale la pena di saperlo.
    Known,
}

/// Che cosa riguarda, e quindi dove si può fare qualcosa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    Computer,
    /// Un'applicazione aperta, con il suo numero.
    Application(u32),
    /// Il registro delle operazioni.
    Log,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advice {
    /// Nome della regola, che non cambia.
    pub rule: &'static str,
    pub weight: Weight,
    pub about: About,
    pub title: String,
    /// Che cosa vuol dire, e che cosa si può fare.
    pub text: String,
    /// I numeri da cui viene.
    pub reason: String,
    /// Secondi dal 1970 dell'ultima operazione che lo riguarda, se viene dal registro.
    pub date: Option<u64>,
}

#[cfg(test)]
extern crate std;
