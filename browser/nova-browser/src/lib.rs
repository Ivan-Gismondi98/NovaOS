//! NOVA Browser: barra degli indirizzi, pagina iniziale e pagine disegnate dal motore isolato.
//!
//! Il browser decide che cosa si apre, che cosa il motore riceve e che cosa si vede attorno alla pagina. Tratta ciò che
//! arriva dal motore come se lo avesse scritto la pagina: vedere `browser/nova-engine-protocol`. Le connessioni con i siti
//! le apre, le cifra e le controlla lui: vedere `browser/nova-browser-network`.

#![forbid(unsafe_code)]

mod address;
mod browser;
mod choices;
mod cookies;
mod downloads;
mod engine;
mod engines;
mod find;
mod history;
mod keys;
mod pages;
mod passwords;
mod permits;
mod programs;
mod safe;
mod settings;
mod shield;
mod sound;
mod view;

pub use browser::{Browser, Motor, Start};
pub use downloads::{Keeper, PLACE, SAVE, STOP};
#[cfg(target_os = "nova")]
pub use engine::start;
#[cfg(target_os = "linux")]
pub use engine::start_local;
pub use engines::engines_for;
pub use find::{FIND, FIND_CLOSE, FIND_NEXT, FIND_PREVIOUS};
pub use history::{
    FORGET_PERIOD, FORGET_VISIT, FORGET_VISITS, HISTORY_LIST, HISTORY_SEARCH, KEEP_HISTORY, PERIOD,
    VISIT,
};
pub use passwords::{ASK_PASSWORD, FORGET_PASSWORD, PUT_PASSWORD, PUT_USER, Secret, Vault};
pub use permits::{PERMIT, PERMIT_AGAIN, PERMIT_NOTIFICATIONS, PERMITS};
pub use safe::{KEY, Random, Safe};
pub use settings::{
    ASK_AGAIN, FORGET, FORGET_SITE, ISOLATE, KEEP_COOKIES, LARGER, NOTIFICATIONS, SEARCH,
    SETTINGS_LIST, SMALLER, TRACE,
};
pub use shield::{DISTRUST, KIND, MODE, OPEN_ANYWAY, PROTECT, PROTECT_AGAIN, SHIELD};
#[cfg(target_os = "nova")]
pub use sound::speakers;
pub use sound::{Horn, Open, Period, SOUND_PERIOD, no_speakers};
pub use view::{
    ADDRESS, ANSWER, BACK, CANCEL, CHOICE, CLEAR, CLOSE_TAB, CONFIRM, FAVORITE, FORWARD, HISTORY,
    LISTED, MUTE, NEW_TAB, PAGE, REFUSE, RELOAD, REOPEN, RETRY, RETURN, SETTINGS, STAR, START_LIST,
    TAB, UNFAVORITE, ZOOM,
};

pub const TITLE: &str = "NOVA Browser";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (1000, 680);
pub const MINIMUM: (u32, u32) = (480, 360);
