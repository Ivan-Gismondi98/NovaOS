//! Regole delle finestre, senza accesso al sistema: non legge dispositivi, non disegna e non invia
//! messaggi.
//!
//! Il servizio grafico comunica a [`WindowManager`] le richieste dei programmi e l'input, poi ne ricava:
//!
//! - gli eventi da inviare a ogni programma, con [`WindowManager::events`];
//! - le finestre da disegnare, con [`WindowManager::compose`] e [`WindowManager::windows`];
//! - gli appunti e chi può leggerli, con [`WindowManager::copy`] e [`WindowManager::paste`];
//! - chi può leggere lo schermo, con [`WindowManager::next_capture`];
//! - le novità sulle finestre per la scrivania, con [`WindowManager::news`];
//! - i programmi da scollegare, con [`WindowManager::take_disconnected`].
//!
//! Le posizioni sono in punti, comuni a tutti gli schermi. Un programma che non legge i propri eventi
//! perde quelli di input, non fa crescere la memoria e non ferma gli altri.
#![no_std]

extern crate alloc;

mod cargo;
mod desktop;
mod desktops;
mod full_screen;
mod geometry;
mod history;
mod input;
mod lock;
mod manager;
mod outbox;
mod overview;
mod sharing;
mod title;
mod window;

mod tests;

pub use geometry::{Bounds, Screen, Style};
pub use input::{Edges, Part, TitleAction, TitleButtons, TitleClicks};
pub use manager::{Changed, MAX_CLIENTS, MAX_WINDOWS, Violation, WindowManager};
pub use outbox::MAX_WAITING;
pub use sharing::{NOTICE_TIME, Outgoing, PasteSource};
pub use title::DrawnTitle;
pub use window::{Content, Fill, Window};

use nova_display_protocol::WindowId;

/// Programma collegato. I numeri non si ripetono.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientId(u64);

/// Memoria consegnata da un programma. I numeri non si ripetono.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowKey {
    pub client: ClientId,
    pub window: WindowId,
}
