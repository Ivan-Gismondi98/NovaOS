//! Permessi delle applicazioni.
//!
//! La stessa domanda riceve sempre la stessa risposta: contano solo il profilo dell'applicazione, ciò
//! che ha dichiarato e le scelte dell'utente. Nessun suggerimento, nemmeno di un'AI, può concedere un
//! permesso.
//!
//! [`rule`] contiene le regole, [`Choices`] le scelte e [`Request`] i messaggi del servizio.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod choices;
pub mod firewall;
mod policy;
mod protocol;

pub use choices::{Choice, Choices, Error, MAX_CHOICES, Owner};
pub use nova_supervision::is_valid_name;
pub use policy::{Evaluation, Profile, Resource, Resources, Rule, rule};
pub use protocol::{
    ADMINISTRATION, Application, MAX_LENGTH, PROTOCOL, Refusal, Reply, Request, SERVICE,
    SavedChoice,
};
