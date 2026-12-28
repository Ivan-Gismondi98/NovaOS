//! Voce italiana del lettore dello schermo, con eSpeak NG: dal testo ai campioni per il servizio audio.
//!
//! È un programma a parte perché eSpeak NG ha la licenza GPL-3.0-or-later: vedere `docs/decisions/0172-voce-italiana.md`.

#[cfg(feature = "supporto")]
pub mod folder;
pub mod natural;
pub mod sound;
pub mod speech;
