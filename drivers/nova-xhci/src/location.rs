//! Posto di un dispositivo tra le porte del controller e dei concentratori.

use core::fmt;

/// Bit occupati da ogni porta nel percorso.
const BITS: u32 = 4;

/// Porta a cui è collegato un dispositivo: quella del controller, poi una per ogni concentratore da attraversare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub(crate) root: u8,
    /// Porte dei concentratori, da quella più vicina al controller nei bit più bassi (`Route String`). Nessuna è
    /// zero.
    pub(crate) route: u32,
}

impl Location {
    /// Concentratori in fila, al massimo.
    pub const MAX_DEPTH: u32 = 5;
    /// Porte utilizzabili di un concentratore: il controller non ne distingue di più.
    pub const MAX_PORTS: u8 = 15;

    /// Porta del controller.
    #[must_use]
    pub const fn root(port: u8) -> Self {
        Self {
            root: port,
            route: 0,
        }
    }

    /// Porta del concentratore collegato qui. Assente se il controller non può raggiungerla.
    #[must_use]
    pub fn behind(self, port: u8) -> Option<Self> {
        let depth = self.depth();
        let is_valid = (1..=Self::MAX_PORTS).contains(&port) && depth < Self::MAX_DEPTH;
        is_valid.then(|| Self {
            route: self.route | u32::from(port) << (BITS * depth),
            ..self
        })
    }

    /// Concentratori da attraversare.
    #[must_use]
    pub fn depth(self) -> u32 {
        (u32::BITS - self.route.leading_zeros()).div_ceil(BITS)
    }

    /// La porta, se è del controller.
    #[must_use]
    pub fn root_port(self) -> Option<u8> {
        (self.route == 0).then_some(self.root)
    }

    /// Posto dell'ultimo concentratore da attraversare e sua porta. Assente per una porta del controller.
    #[must_use]
    pub fn parent(self) -> Option<(Self, u8)> {
        let shift = BITS * self.depth().checked_sub(1)?;
        let port = self.route >> shift;
        let parent = Self {
            route: self.route & !(port << shift),
            ..self
        };
        Some((parent, port as u8))
    }

    /// Per arrivare qui si attraversa il concentratore collegato a `hub`.
    #[must_use]
    pub fn is_behind(self, hub: Self) -> bool {
        let known = (1 << (BITS * hub.depth())) - 1;
        self.root == hub.root && self.depth() > hub.depth() && self.route & known == hub.route
    }
}

/// Le porte in ordine, separate da un punto, come "3.1".
impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.root)?;
        for index in 0..self.depth() {
            write!(formatter, ".{}", self.route >> (BITS * index) & 0xf)?;
        }
        Ok(())
    }
}
