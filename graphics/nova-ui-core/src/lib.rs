//! Nucleo del toolkit NOVA: descrizione dei componenti, disposizione, input e semantica.
//!
//! Il percorso di un frame è sempre lo stesso:
//!
//! 1. l'applicazione descrive i livelli con [`Node`] e [`Layer`];
//! 2. [`Frame::new`] calcola posizioni e testi con le misure di un [`TextMeasurer`];
//! 3. [`Interaction::handle`] trasforma tastiera e puntatore in [`Action`];
//! 4. [`Frame::paint`] produce una [`Scene`] e [`Frame::semantics`] l'albero accessibile.
//!
//! Il crate non disegna e non sceglie una libreria grafica: chi esegue la [`Scene`] sta
//! fuori. Lo stato appartiene all'applicazione, quindi un componente non può mostrare un
//! valore che nessuno ha fornito.
#![no_std]

extern crate alloc;

mod bitmap;
mod edit;
mod frame;
mod geometry;
mod grid;
mod input;
mod node;
mod paint;
mod scene;
mod scroll;
mod semantics;
mod spoken;
mod text;

#[cfg(test)]
mod tests;

pub use bitmap::Bitmap;
pub use edit::{EditCommand, Motion, TextEdit};
pub use frame::{Frame, Hit, Problem, dock_window_area, icon_factor, preview_area};
pub use geometry::{Point, Rect};
pub use grid::{Cell, Grid, GridCursor, GridCursorShape, GridRun};
pub use input::{Action, Interaction, Key, UiEvent};
pub use node::{
    Align, Availability, ButtonStyle, Layer, LayerColor, LayerStyle, Length, Modality, Node,
    Placement, Surface, TextRole, WidgetId, Zoom, ZoomFrom,
};
pub use scene::{Command, Paint, Scene};
pub use semantics::{Position, Role, SemanticNode, Toggled};
pub use spoken::Narrator;
pub use text::{TextMeasurer, Writing, fit, has_east_asian, has_rtl, is_rtl};
