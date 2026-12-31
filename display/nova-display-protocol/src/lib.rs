//! Protocollo tra il servizio grafico e i programmi che mostrano finestre.
//!
//! Ogni programma ha un solo canale, sul quale invia [`Request`] e riceve [`Event`]. Le richieste non
//! hanno risposta: il loro effetto arriva come evento.
//!
//! 1. Il programma chiede una finestra con [`Request::Open`] e riceve [`EventKind::Configured`], con
//!    dimensioni e ingrandimento scelti dal servizio.
//! 2. Crea una memoria condivisa adatta, vedere [`Layout`], e la consegna con [`Request::Attach`]. La
//!    memoria contiene due immagini: mentre una è sullo schermo il programma disegna l'altra.
//! 3. Mostra ciò che ha disegnato con [`Request::Present`]. Da quel momento non può più modificare
//!    l'immagine, finché non riceve [`EventKind::Released`], vedere [`Images`].
//! 4. A ogni nuova configurazione ricomincia dal punto 2. Fino alla prima immagine nuova resta visibile
//!    quella precedente. Il servizio invia una configurazione solo quando il programma ha consegnato la
//!    memoria per quella precedente.
//!
//! Una richiesta per una finestra che non esiste, per esempio perché rifiutata, non ha effetto. Una
//! memoria sostituita non serve più al programma: le sue immagini non vengono restituite.
//!
//! Il canale lo consegna chi avvia il programma, vedere [`control`].
//!
//! Con [`Request::Copy`] un programma mette un testo negli appunti, con [`Request::Paste`] lo legge e con
//! [`Request::Capture`] legge lo schermo. La memoria la fornisce sempre chi chiede: il servizio non ne
//! occupa per conto di altri. Ciò che non è permesso riceve [`EventKind::Denied`].
//!
//! Un programma riceve solo gli eventi delle proprie finestre, non conosce la loro posizione sullo
//! schermo né l'esistenza delle altre. Chi invia un messaggio errato perde il canale e le finestre.
//!
//! Fa eccezione la scrivania, che chi l'avvia indica con [`control::Rights::is_desktop`]: apre superfici fisse
//! con [`Request::OpenPanel`] e conosce titolo e programma di ogni finestra attraverso [`News`], ma non il
//! contenuto. Riceve anche le notifiche dei programmi, inviate con [`Request::Notify`] da chi ha
//! [`control::Rights::can_notify`].
//!
//! Ciò che l'utente trascina può uscire da una finestra solo verso la scrivania, con [`Request::Carry`].

#![no_std]
#![forbid(unsafe_code)]

mod cargo;
pub mod control;
mod desktop;
mod event;
mod geometry;
mod image;
mod message;
pub mod reader;
mod request;
mod title;
mod title_image;

use core::time::Duration;

pub use cargo::{Cargo, Destination, Load};
pub use desktop::{
    Copied, Desktops, MAX_PREVIEWS, Margins, News, Notification, OpenWindow, Panel, Place,
    Previews, Shortcut, Slot,
};
pub use event::{
    Appearance, Button, Configuration, Denial, Event, EventKind, KeyboardLayout, MAX_EVENTS,
    Modifiers, Motion, Operation, Phase, Pointing, Refusal, ScreenInfo, ThemeName,
    TransparencyCost, decode_events, encode_events,
};
pub use geometry::{Area, MAX_SIDE, Point, Scale, Size};
pub use image::{Image, Images, Layout, NotDrawable, PIXEL_LENGTH};
pub use message::Message;
pub use request::{Cursor, Damage, MAX_AREAS, MAX_REQUEST_LENGTH, Request};
pub use title::{Speech, Text, Title};
pub use title_image::{MAX_TITLE_IMAGE, TitleImage};

/// Nome del servizio.
pub const SERVICE: &str = "display";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4449_0004;
/// Tipo dei messaggi del servizio: uno o più eventi, vedere [`decode_events`]. Gli altri tipi sono di [`News`].
pub const EVENTS: u32 = 1;

/// Byte di un testo negli appunti, al massimo.
pub const MAX_CLIPBOARD: usize = 1 << 20;
/// Quanto resta negli appunti un testo copiato con [`Request::CopyBriefly`].
pub const BRIEF_COPY: Duration = Duration::from_secs(60);

/// Finestra di un programma. Il numero lo sceglie il programma e vale solo sul suo canale. Dopo la chiusura
/// non va riusato: gli eventi già in viaggio sembrerebbero della nuova finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u32);

fn word(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}
