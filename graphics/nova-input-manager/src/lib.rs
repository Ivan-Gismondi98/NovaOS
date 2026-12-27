//! Input Manager: riceve gli eventi di tastiere, mouse e schermi tattili e aziona le finestre.
//!
//! Tiene lo stato di ogni dispositivo, muove il puntatore, produce i caratteri secondo la disposizione di
//! tastiera e riconosce scorciatoie e gesti del sistema con le regole di `nova-interaction`. Tutto il resto
//! va alla finestra che ne ha diritto, scelta da `nova-window-manager`.
//!
//! Non legge i dispositivi e non misura il tempo: eventi e istanti arrivano da fuori.
#![no_std]

extern crate alloc;

mod keyboard;
mod layout;
mod manager;

#[cfg(test)]
mod tests;
mod titles;

pub use layout::Layout;
pub use manager::{DeviceId, InputManager};
pub use titles::title_clicks;
