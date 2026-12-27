//! Controlli rapidi: la scrivania li mostra, ma i canali di rete, audio e aggiornamenti restano qui.

use std::time::Duration;

use nova_app_protocol::{Controls, Network, Refusal, System, Volume};
use nova_audio_client::{Volume as Level, WHOLE};

use crate::Channels;

/// Come per rete e audio: un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Stato attuale. Ciò che un servizio non dice risulta assente.
pub(crate) fn read(channels: &Channels) -> Controls {
    let network = channels.network.as_ref();
    let network = network.and_then(|network| network.status().ok());
    let audio = channels.audio.as_ref();
    let sound = audio.and_then(|audio| audio.status(WHOLE).ok());
    let updates = channels.updates.as_ref();
    let versions = updates.and_then(|updates| updates.versions(TIMEOUT).ok());
    Controls {
        network: network.map(|status| {
            let has_address = status.address.is_some() || status.addresses_v6[0].is_some();
            match (status.is_connected, has_address) {
                (false, _) => Network::Unplugged,
                (true, false) => Network::Waiting,
                (true, true) => Network::Connected,
            }
        }),
        // Senza altoparlanti il volume non cambierebbe nulla.
        volume: sound
            .filter(|status| status.access.can_play)
            .and_then(|status| Volume::new(status.volume.level(), status.volume.is_muted)),
        system: versions.map(|versions| System {
            version: versions.active,
            ready: versions.ready,
        }),
    }
}

pub(crate) fn set_volume(channels: &Channels, volume: Volume) -> Result<(), Refusal> {
    let audio = channels.audio.as_ref().ok_or(Refusal::Unavailable)?;
    let level = Level::new(volume.level(), volume.is_muted).ok_or(Refusal::Request)?;
    audio
        .set_volume(WHOLE, level)
        .map_err(|_| Refusal::Unavailable)
}
