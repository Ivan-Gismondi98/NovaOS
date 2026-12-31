//! Canali verso i servizi, che restano qui: le applicazioni ne ricevono altri, con meno diritti.

use std::time::Duration;

use nova_audio_client::Audio;
use nova_clock_client::Clock;
use nova_device_access_client::Cards;
use nova_display_client::Door;
use nova_external_disks::ExternalDisks;
use nova_net_client::Network;
use nova_package_client::Packages;
use nova_permissions_client::Permissions;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_secrets_client::Secrets;
use nova_session_door::{Door as Services, Lost, Suspension};
use nova_system_sounds_client::SystemSounds;
use nova_update_client::Updates;
use nova_update_search_control::Search;

/// Canali dell'utente che la scrivania non riceve.
pub struct Channels {
    pub permissions: Permissions,
    pub secrets: Secrets,
    /// Assenti se il computer non ha una scheda adatta.
    pub network: Option<Network>,
    pub audio: Option<Audio>,
    /// Assente se il servizio non funziona.
    pub sounds: Option<SystemSounds>,
    /// Assente se il computer si avvia da un supporto di installazione, o se il servizio non funziona.
    pub updates: Option<Updates>,
    /// Ricerca delle nuove versioni. Assente anche senza rete.
    pub search: Option<Search>,
    /// Assenti se il servizio non funziona.
    pub packages: Option<Packages>,
    pub clock: Option<Clock>,
    /// Schede che si possono togliere a computer acceso. Assente per un ospite.
    pub cards: Option<Cards>,
    /// Ingresso al servizio grafico. Anche la scrivania ne riceve uno, per le proprie finestre.
    pub display: Option<Door>,
    /// Dischi esterni con il diritto di ripararli, che va soltanto al servizio che ripara.
    pub repairs: Option<ExternalDisks>,
    /// Permette di sapere quante risorse del computer sono in uso.
    pub machine: Option<Handle>,
    /// Da qui si ritrovano i servizi che si sono interrotti.
    pub door: Option<Services>,
}

impl Channels {
    /// Vero se la sessione può sospendere il computer.
    pub(crate) fn can_suspend(&mut self) -> bool {
        let answer = self.door.as_ref().map(Services::can_suspend);
        self.forget_door(answer).unwrap_or_default()
    }

    /// Vero se il firmware impone Secure Boot, falso se non lo fa. Assente se non si sa.
    pub(crate) fn secure_boot(&mut self) -> Option<bool> {
        let answer = self.door.as_ref().map(Services::secure_boot);
        self.forget_door(answer).flatten()
    }

    /// Vero se i dati di questo computer sono cifrati sul disco. Assente se non si sa.
    pub(crate) fn has_encrypted_data(&mut self) -> Option<bool> {
        let answer = self.door.as_ref().map(Services::has_encrypted_data);
        self.forget_door(answer)
    }

    /// Chiede di sospendere il computer.
    pub(crate) fn suspend(&mut self) -> Suspension {
        let answer = self.door.as_ref().map(Services::suspend);
        self.forget_door(answer).unwrap_or(Suspension::Unavailable)
    }

    /// Dopo un errore l'ingresso non si può più usare.
    fn forget_door<T>(&mut self, answer: Option<Result<T, Lost>>) -> Option<T> {
        match answer? {
            Ok(answer) => Some(answer),
            Err(Lost) => {
                self.door = None;
                None
            }
        }
    }

    /// Chiede un altro canale verso ogni servizio che ha chiuso il proprio. Se intanto il servizio sta ripartendo, attende.
    pub(crate) fn renew(&mut self) {
        let door = &mut self.door;
        renew(
            door,
            nova_net_client::SERVICE,
            &mut self.network,
            |it| &it.0,
            Network,
        );
        renew(
            door,
            nova_audio_client::SERVICE,
            &mut self.audio,
            |it| &it.0,
            Audio,
        );
        renew(
            door,
            nova_system_sounds_client::SERVICE,
            &mut self.sounds,
            |it| &it.0,
            SystemSounds,
        );
        renew(
            door,
            nova_update_client::SERVICE,
            &mut self.updates,
            |it| &it.0,
            Updates,
        );
        renew(
            door,
            nova_package_client::SERVICE,
            &mut self.packages,
            |it| &it.0,
            Packages,
        );
        renew(
            door,
            nova_clock_client::SERVICE,
            &mut self.clock,
            |it| &it.0,
            Clock,
        );
    }
}

/// Un servizio che non torna resta assente, e non si chiede più.
fn renew<S>(
    door: &mut Option<Services>,
    name: &str,
    service: &mut Option<S>,
    channel: fn(&S) -> &Channel,
    new: fn(Channel) -> S,
) {
    if service
        .as_ref()
        .is_none_or(|service| !is_closed(channel(service)))
    {
        return;
    }
    let opened = door.as_ref().map_or(Ok(None), |door| door.open(name));
    *service = match opened {
        Ok(channel) => channel.map(new),
        Err(Lost) => {
            *door = None;
            None
        }
    };
}

/// Questi servizi scrivono solo per rispondere: tra una richiesta e l'altra non c'è nulla da ricevere.
fn is_closed(channel: &Channel) -> bool {
    let received = channel.receive(&mut [], Some(Duration::ZERO));
    matches!(received, Err(CallError::Closed))
}
