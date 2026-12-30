//! Ciò che la finestra chiede al sistema.

use nova_audio_protocol::Device;
use nova_backup_control::{CopyId, Item, Request as BackupRequest, State as BackupState};
use nova_clock_protocol::network::State as NetworkTime;
use nova_file_choice::{Chosen, Wanted};
use nova_intelligence_protocol::{Reply as IntelligenceReply, Request as IntelligenceRequest};
use nova_package_protocol::Application;
use nova_permissions::Resource;
use nova_preferences::{Gestures, Preferences};
use nova_sound::Direction;
use nova_system_sounds::protocol::{Outcome, Request};
use nova_system_sounds::{Profile, Volume};
use nova_update_protocol::Versions;
use nova_update_search_control::State as SearchState;
use nova_vpn_protocol::Summary;
use nova_wifi_protocol::Failure as WifiFailure;

use crate::Page;
use crate::account::{Question, Refusal, User};
use crate::backups::BackupContents;
use crate::cards::{CardChange, CardError, CardList};
use crate::network::{Connection, FirewallChange};
use crate::online::{SearchChange, SearchError};
use crate::packages::{PackageError, PackageFile};
use crate::updates::{Installation, UpdateError, UpdateFile};
use crate::vpn::{VpnChange, VpnError, Vpns};
use crate::wifi::{Wifi, WifiChange};

/// Servizi del sistema, o le loro veci nelle prove. Gli errori sono frasi per l'utente.
pub trait Services {
    fn preferences(&mut self) -> Result<Preferences, String>;

    /// Cambia una o più preferenze, nel formato di [`Preferences::changed`].
    fn change(&mut self, text: &str) -> Result<(), String>;

    /// Come usare mouse, tasti e gesti.
    fn gestures(&mut self) -> Result<Gestures, String>;

    /// Come [`Self::change`], nel formato di [`Gestures::changed`].
    fn change_gestures(&mut self, text: &str) -> Result<(), String>;

    /// Nomi dei profili di interazione salvati dall'utente.
    fn profiles(&mut self) -> Result<Vec<String>, String>;

    /// Il testo di un profilo salvato, per [`Gestures::with_profile`].
    fn read_profile(&mut self, name: &str) -> Result<String, String>;

    /// Salva un profilo con un nome nuovo.
    fn save_profile(&mut self, name: &str, text: &str) -> Result<(), String>;

    /// Applicazioni installate, in ordine di nome.
    fn applications(&mut self) -> Vec<Entry>;

    /// Identificativo e nome delle applicazioni che possono avere una finestra, comprese quelle del sistema.
    fn windowed(&mut self) -> Vec<(String, String)>;

    /// Registra la scelta su un permesso, anche per le prossime sessioni.
    fn choose(&mut self, name: &str, resource: Resource, is_allowed: bool) -> Result<(), String>;

    /// Volume di tutto il computer. Assente senza un'uscita audio, o se il suo servizio non risponde.
    fn volume(&mut self) -> Option<Volume>;

    /// Restituisce il volume che vale davvero, o niente se non è cambiato.
    fn set_volume(&mut self, volume: Volume) -> Option<Volume>;

    /// Dispositivi con cui ascoltare o registrare, dal preferito.
    fn sound_devices(&mut self) -> Vec<Device>;

    /// Falso se non è cambiato, per esempio perché il dispositivo è appena stato tolto.
    fn choose_sound_device(&mut self, direction: Direction, number: u32) -> bool;

    /// Preferenze dei suoni di sistema.
    fn sounds(&mut self) -> Result<Sounds, String>;

    /// Cambia le preferenze dei suoni.
    fn change_sounds(&mut self, request: &Request<'_>) -> Result<(), String>;

    /// Fa sentire il suono di un evento, anche se è spento.
    fn listen(&mut self, id: &str) -> Result<(), String>;

    /// Usa un file dell'utente al posto del suono di un evento.
    fn replace_sound(&mut self, id: &str, content: &[u8]) -> Result<(), String>;

    /// Apre la finestra di sistema per scegliere un file. Che cosa ha deciso l'utente arriva con
    /// [`Self::chosen_file`].
    fn choose_file(&mut self, wanted: &Wanted) -> Result<(), String>;

    /// Dopo [`Self::choose_file`], una volta sola: il file, o niente se l'utente ha rinunciato. Assente finché non ha
    /// deciso.
    fn chosen_file(&mut self) -> Option<Option<Chosen>>;

    /// Pagina che l'utente ha chiesto da un altro programma, una volta sola.
    fn wanted_page(&mut self) -> Option<Page>;

    /// Da attendere per [`Self::chosen_file`] e [`Self::wanted_page`].
    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle>;

    /// Chi usa il computer.
    fn user(&mut self) -> Result<User, String>;

    /// Se chi usa il computer deve riscrivere la password per installare da RustyStore.
    fn asks_password(&mut self) -> bool;

    /// Invia una richiesta alla volta: la risposta arriva con [`Self::answer`].
    fn ask(&mut self, question: &Question<'_>);

    /// Gli utenti del computer, dopo una risposta positiva a [`Question::Administer`].
    fn users(&mut self) -> Result<Vec<User>, Refusal>;

    /// La risposta, se è arrivata.
    fn answer(&mut self) -> Option<Result<(), Refusal>>;

    /// Indirizzi e protezioni della rete.
    fn network(&mut self) -> Connection;

    /// Cambia le protezioni, dopo una risposta positiva a [`Question::Administer`].
    fn change_firewall(&mut self, change: &FirewallChange) -> Result<(), Refusal>;

    /// Reti Wi-Fi vicine e conservate, e quella in uso. Assenti se la sessione non può sceglierle.
    fn wifi(&mut self) -> Option<Wifi>;

    /// L'esito di un collegamento si legge poi con [`Self::wifi`].
    fn change_wifi(&mut self, change: WifiChange<'_>) -> Result<(), WifiFailure>;

    /// Le VPN conservate e quella in uso. Assenti se la sessione non le può usare.
    fn vpns(&mut self) -> Option<Vpns>;

    /// Che cosa fa una VPN conservata, senza le chiavi.
    fn describe_vpn(&mut self, id: u32) -> Option<Summary>;

    fn change_vpn(&mut self, change: VpnChange) -> Result<(), VpnError>;

    /// Legge una configurazione senza conservarla.
    fn prepare_vpn(&mut self, content: &[u8]) -> Result<Summary, VpnError>;

    /// Conserva l'ultima letta con [`Self::prepare_vpn`], dopo una risposta positiva a [`Question::Administer`].
    fn add_vpn(&mut self, name: &str) -> Result<(), VpnError>;

    /// Versioni del sistema sul disco. Assenti se non se ne possono installare.
    fn versions(&mut self) -> Option<Versions>;

    /// Apre la finestra di sistema per scegliere una versione da installare. Che cosa ha deciso l'utente arriva con
    /// [`Self::chosen_update`].
    fn choose_update(&mut self) -> Result<(), String>;

    /// Dopo [`Self::choose_update`], una volta sola: il file, o niente se l'utente ha rinunciato. Assente finché non ha
    /// deciso.
    fn chosen_update(&mut self) -> Option<Result<Option<UpdateFile>, UpdateError>>;

    /// Lascia l'ultimo file scelto, e il suo disco.
    fn forget_update(&mut self);

    /// Comincia a installare l'ultimo file scelto, dopo una risposta positiva a [`Question::Administer`].
    fn install_update(&mut self) -> Result<(), UpdateError>;

    /// A che punto è, dopo [`Self::install_update`]. La fine arriva una volta sola.
    fn installation(&mut self) -> Installation;

    /// Chiede di fermarsi: l'installazione finisce poco dopo.
    fn stop_update(&mut self);

    /// A che punto è la ricerca in rete delle nuove versioni. Assente se il programma che cerca non risponde.
    fn search(&mut self) -> Option<SearchState>;

    /// La risposta è immediata: ciò che richiede tempo si segue con [`Self::search`].
    fn change_search(&mut self, change: SearchChange) -> Result<(), SearchError>;

    /// Applicazioni che si possono aggiornare e rimuovere. Assenti se il loro servizio non risponde.
    fn packages(&mut self) -> Option<Vec<Application>>;

    /// Come [`Self::choose_update`], per un'applicazione.
    fn choose_package(&mut self) -> Result<(), String>;

    /// Come [`Self::chosen_update`], dopo [`Self::choose_package`].
    fn chosen_package(&mut self) -> Option<Result<Option<PackageFile>, PackageError>>;

    fn forget_package(&mut self);

    /// Comincia a installare l'ultimo file scelto, dopo una risposta positiva a [`Question::Administer`].
    fn install_package(&mut self) -> Result<(), PackageError>;

    /// A che punto è, dopo [`Self::install_package`]. La fine arriva una volta sola.
    fn package_installation(&mut self) -> Installation<PackageError>;

    fn stop_package(&mut self);

    /// Rimuove un'applicazione, dopo una risposta positiva a [`Question::Administer`].
    fn remove_package(&mut self, name: &str) -> Result<(), PackageError>;

    /// Chiede qualcosa all'intelligenza artificiale locale, che risponde subito. Assente se il servizio non c'è.
    fn intelligence(&mut self, request: &IntelligenceRequest) -> Option<IntelligenceReply>;

    /// Le schede che si possono togliere a computer acceso, e quelle ricordate. Assenti se la sessione non le può usare.
    fn cards(&mut self) -> Option<CardList>;

    /// È pronto quando l'elenco è cambiato. Un'attesa riuscita lo riporta com'era: chi la fa deve leggere l'elenco.
    #[cfg(target_os = "nova")]
    fn cards_handle(&self) -> Option<&nova_rt::ipc::Handle>;

    /// Per autorizzare e revocare serve una risposta positiva a [`Question::Administer`].
    fn change_cards(&mut self, change: CardChange) -> Result<(), CardError>;

    /// Secondi dal 1970.
    fn date(&mut self) -> u64;

    /// Vero se un amministratore ha regolato la data. Assente se il servizio dell'orologio non risponde.
    fn is_date_corrected(&mut self) -> Option<bool>;

    /// Regola la data, in secondi dal 1970, o torna a quella dell'orologio del computer. Serve una risposta positiva a
    /// [`Question::Administer`].
    fn set_date(&mut self, date: Option<u64>) -> Result<(), Refusal>;

    /// I server da cui viene la data, e com'è andata l'ultima volta. Assente se il servizio dell'orologio non risponde.
    fn network_time(&mut self) -> Option<NetworkTime>;

    /// Sceglie i server, scritti come `nova_clock_protocol::network::read_servers`, o nessuno. Serve una risposta positiva a
    /// [`Question::Administer`].
    fn set_time_servers(&mut self, servers: &str) -> Result<(), Refusal>;

    /// A che punto sono le copie di sicurezza. Assente se il loro servizio non risponde.
    fn backups(&mut self) -> Option<BackupState>;

    /// Dischi, copie e chiave di recupero.
    fn backup_contents(&mut self) -> BackupContents;

    /// Una cartella della copia letta con [`BackupRequest::Browse`]. Il percorso parte dai documenti.
    fn backup_items(&mut self, copy: CopyId, folder: &str) -> Option<Vec<Item>>;

    /// Falso se il servizio rifiuta, o sta già facendo altro.
    fn change_backups(&mut self, request: &BackupRequest<'_>) -> bool;

    /// Porta tra i documenti i file appena ripristinati.
    fn keep_restored(&mut self) -> bool;

    /// Nome e valore di ciò che si sa sul computer.
    fn facts(&mut self) -> Vec<(String, String)>;
}

/// Preferenze dei suoni di sistema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sounds {
    pub profile: Profile,
    pub volume: Volume,
    /// Identificatore di ogni evento, e se il suo suono è acceso.
    pub events: Vec<(String, bool)>,
    /// Identificatori degli eventi che usano un file dell'utente.
    pub replaced: Vec<String>,
}

/// Il file scelto dall'utente non è un suono adatto: vedere [`nova_system_sounds::Wave`].
pub const WRONG_SOUND: &str = "Questo file non va bene: serve un WAV di 10 secondi al massimo, stereo, a 16 bit e 48000 \
                               campioni al secondo.";

/// Spiega perché un suono chiesto dall'utente non si sente.
pub fn heard(outcome: Outcome) -> Result<(), String> {
    Err(match outcome {
        Outcome::Played => return Ok(()),
        Outcome::Disabled => "I suoni di sistema sono in silenzio, o il volume è a zero.",
        Outcome::Limited => "Ci sono troppi suoni insieme. Riprova tra poco.",
        Outcome::Unavailable => {
            "Il suono non si può ascoltare: manca un'uscita audio, o il file non si può leggere."
        }
    }
    .into())
}

/// Applicazione installata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Identificativo.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    pub permissions: Vec<Permission>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub resource: Resource,
    /// Perché lo chiede, con le parole dell'applicazione.
    pub reason: String,
    pub grant: Grant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Allowed,
    Denied,
    /// L'utente non ha ancora scelto: l'applicazione non lo ha.
    Undecided,
    /// Si può concedere solo per una sessione, quando l'applicazione lo chiede.
    SessionOnly,
}

/// Nome e valore di ciò che si sa sul computer, con la versione di questo programma, che è quella del sistema.
#[must_use]
pub fn facts(architecture: &str) -> Vec<(String, String)> {
    vec![
        ("Sistema".into(), "NOVA OS".into()),
        ("Versione".into(), env!("CARGO_PKG_VERSION").into()),
        ("Architettura".into(), architecture.into()),
    ]
}
