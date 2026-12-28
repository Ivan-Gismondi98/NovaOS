//! NOVA Browser: barra degli indirizzi, pagina iniziale e pagine disegnate dal motore isolato.
//!
//! Il browser decide che cosa si apre, che cosa il motore riceve e che cosa si vede attorno alla pagina. Tratta ciò che
//! arriva dal motore come se lo avesse scritto la pagina: vedere `browser/nova-engine-protocol`. Le connessioni con i siti
//! le apre, le cifra e le controlla lui: vedere `browser/nova-browser-network`.

#![forbid(unsafe_code)]

mod address;
mod browser;
mod engine;
mod keys;
mod pages;
mod view;

pub use browser::{Browser, Motor, Start};
#[cfg(target_os = "nova")]
pub use engine::start;
#[cfg(target_os = "linux")]
pub use engine::start_local;
pub use view::{
    ADDRESS, ANSWER, BACK, CANCEL, CHOICE, CLEAR, CONFIRM, FORWARD, LISTED, MUTE, PAGE, RELOAD,
    REOPEN, RETRY, RETURN,
};

pub const TITLE: &str = "NOVA Browser";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (1000, 680);
pub const MINIMUM: (u32, u32) = (480, 360);
