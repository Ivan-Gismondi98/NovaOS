//! Codice da provare: tutto ciò che legge dati arrivati da un disco, dalla rete, da un dispositivo, dal
//! firmware, da un file o da un altro programma.

mod certificates;
mod devices;
mod disks;
mod files;
mod messages;
mod network;
mod terminals;
mod vpn;
mod wifi;

/// Bersaglio delle prove.
pub(crate) struct Target {
    pub(crate) name: &'static str,
    /// Dati validi da cui partire.
    pub(crate) seeds: fn() -> Vec<Vec<u8>>,
    /// Usa i dati, qualunque valore abbiano. Un errore è un `panic`, oppure una prova che non finisce.
    pub(crate) run: fn(&[u8]),
    /// Le modifiche non cambiano la lunghezza dei dati, né la posizione delle loro parti.
    pub(crate) is_fixed: bool,
}

pub(crate) fn all() -> impl Iterator<Item = &'static Target> {
    [
        disks::TARGETS,
        network::TARGETS,
        certificates::TARGETS,
        devices::TARGETS,
        files::TARGETS,
        messages::TARGETS,
        terminals::TARGETS,
        vpn::TARGETS,
        wifi::TARGETS,
    ]
    .into_iter()
    .flatten()
}
