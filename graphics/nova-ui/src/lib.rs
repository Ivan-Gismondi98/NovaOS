//! Applicazioni con i componenti di NOVA.
//!
//! Un'applicazione descrive la propria schermata e reagisce alle azioni dell'utente: vedere [`Application`]. Al
//! resto pensa questo crate: [`View`] trasforma gli eventi della finestra in azioni e la schermata in pixel, e
//! `run` la collega al servizio grafico. Il disegno avviene nel programma, che consegna solo immagini.

#![forbid(unsafe_code)]

mod date;
mod file_icon;
mod fold;
mod input;
mod size;
mod view;
#[cfg(target_os = "nova")]
mod window;

pub use nova_display_protocol::{
    Button, Cargo, Cursor, KeyboardLayout, Load, Message, Modifiers, ScreenInfo, TransparencyCost,
};
pub use nova_icons::IconStore;
pub use nova_theme as theme;
pub use nova_ui_core as core;

pub use date::{calendar, first_second, short_date};
pub use file_icon::file_icon;
pub use fold::fold;
pub use size::size;
pub use view::{Application, ClipboardRequest, Drag, GridEvent, PageEvent, Pinch, Shortcut, View};
#[cfg(target_os = "nova")]
pub use window::{Center, Options, Problem, Surface, run, run_centered};
