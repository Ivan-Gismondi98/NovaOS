//! RustyTerminal: la finestra di un programma da riga di comando.
//!
//! [`Terminal`] mostra ciò che il programma scrive e gli porta i tasti. Il programma è un [`Program`].

#![forbid(unsafe_code)]

mod colors;
mod input;
mod paint;
mod selection;
#[cfg(target_os = "nova")]
mod system;
mod terminal;

#[cfg(target_os = "nova")]
pub use system::run;
pub use terminal::{Ending, MINIMUM, Program, SIZE, Terminal};

/// Carattere a larghezza fissa.
pub const FONT: &[u8] = include_bytes!("../assets/NotoSansMono.ttf");
