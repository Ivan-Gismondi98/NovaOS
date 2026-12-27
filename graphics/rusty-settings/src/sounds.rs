//! Pagina del volume e dei suoni di sistema.

use std::time::{Duration, Instant};

use nova_file_choice::Wanted;
use nova_system_sounds::protocol::Request;
use nova_system_sounds::{MAX_FILE, Preset, Profile, Volume};
use nova_ui::core::{ButtonStyle, Node, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::pages::{RESET, STEP, adjust, arrange, caption, group, heading, reset};
use crate::{Page, Settings, Sounds};

pub(crate) const VOLUME: WidgetId = WidgetId::new("volume-suoni");
pub(crate) const COMPUTER_VOLUME: WidgetId = WidgetId::new("volume-computer");
const COMPUTER_MUTE: WidgetId = WidgetId::new("silenzio-computer");
const MUTE: WidgetId = WidgetId::new("silenzio");
const PROFILE: WidgetId = WidgetId::new("profilo-suoni");
const SOUND: WidgetId = WidgetId::new("suono");
const LISTEN: WidgetId = WidgetId::new("ascolta");
/// Sceglie un file, o torna al suono originale.
const REPLACE: WidgetId = WidgetId::new("sostituisci");
const CONFIRM: WidgetId = WidgetId::new("conferma-suoni");
const CANCEL: WidgetId = WidgetId::new("annulla-suoni");

const PROFILES: [(Profile, &str); 5] = [
    (Profile::Preset(Preset::Silent), "Silenzioso"),
    (Profile::Preset(Preset::Minimal), "Minimal"),
    (Profile::Preset(Preset::Standard), "Standard"),
    (Profile::Preset(Preset::Complete), "Completo"),
    (Profile::Custom, "Personalizzato"),
];

/// Ogni quanto si rilegge il volume del computer mentre la pagina è aperta: si cambia anche dai Controlli rapidi.
const REFRESH: Duration = Duration::from_secs(2);

/// Volume di tutto il computer, come lo ha detto l'ultima volta il servizio audio.
#[derive(Debug, Default)]
pub(crate) struct ComputerVolume {
    volume: Option<Volume>,
    read_at: Option<Instant>,
}

/// File con cui si può sostituire un suono.
fn wanted() -> Option<Wanted> {
    Wanted::new(&["wav"], u32::try_from(MAX_FILE).ok()?)
}

/// Livello indicato da un cursore, a passi di [`STEP`].
fn level(value: f32) -> u8 {
    (STEP * (value.clamp(0.0, 1.0) * 100.0 / f32::from(STEP)).round() as u16) as u8
}

/// Evento che può avere un suono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Come in `assets/audio/catalogo.txt`.
    pub id: &'static str,
    /// Nome per l'utente, come in `docs/audio/suoni/NOVA_SOUND_CATALOG.csv`.
    pub name: &'static str,
    /// Falso se nessuna parte del sistema lo segnala ancora.
    pub is_used: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub title: &'static str,
    /// Che cosa cambia oltre al suono.
    pub note: Option<&'static str>,
    pub events: &'static [Event],
}

const fn used(id: &'static str, name: &'static str) -> Event {
    Event {
        id,
        name,
        is_used: true,
    }
}

const fn future(id: &'static str, name: &'static str) -> Event {
    Event {
        is_used: false,
        ..used(id, name)
    }
}

/// Eventi del catalogo, nell'ordine in cui la pagina li mostra.
pub const EVENTS: &[Group] = &[
    Group {
        title: "Alimentazione",
        note: Some(
            "Senza il suono di spegnimento il computer si spegne e si riavvia circa 5 secondi prima.",
        ),
        events: &[
            used("alimentazione.avvio", "Avvio completato"),
            used("alimentazione.spegnimento", "Spegnimento"),
        ],
    },
    Group {
        title: "Sessione",
        note: None,
        events: &[
            used("sessione.accesso", "Accesso utente completato"),
            used("sessione.uscita", "Disconnessione utente"),
            used("sessione.blocco", "Schermo bloccato"),
            used("sessione.sblocco", "Schermo sbloccato"),
            future("sessione.sospensione", "Sistema in sospensione"),
            future("sessione.risveglio", "Sistema risvegliato"),
        ],
    },
    Group {
        title: "Notifiche",
        note: None,
        events: &[
            used("notifiche.ordinaria", "Notifica ordinaria"),
            used("notifiche.avviso", "Avviso importante"),
            used("notifiche.errore", "Errore di sistema"),
            used("notifiche.completata", "Operazione completata"),
            used("notifiche.fallita", "Operazione fallita"),
            used("notifiche.conferma", "Richiesta di conferma"),
        ],
    },
    Group {
        title: "Rete",
        note: None,
        events: &[
            used("rete.persa", "Connessione di rete persa"),
            used("rete.ripristinata", "Connessione di rete ripristinata"),
        ],
    },
    Group {
        title: "Dispositivi",
        note: None,
        events: &[
            used("dispositivi.usb-collegato", "Dispositivo USB collegato"),
            used("dispositivi.usb-rimosso", "Dispositivo USB rimosso"),
            used(
                "dispositivi.non-riconosciuto",
                "Dispositivo non riconosciuto",
            ),
            future(
                "dispositivi.bluetooth-collegato",
                "Dispositivo Bluetooth collegato",
            ),
            future(
                "dispositivi.bluetooth-scollegato",
                "Dispositivo Bluetooth scollegato",
            ),
            future(
                "dispositivi.alimentatore-collegato",
                "Alimentatore collegato",
            ),
            future(
                "dispositivi.alimentatore-scollegato",
                "Alimentatore scollegato",
            ),
        ],
    },
    Group {
        title: "Batteria",
        note: None,
        events: &[
            future("batteria.scarica", "Batteria scarica"),
            future("batteria.critica", "Batteria critica"),
            future("batteria.carica", "Batteria carica"),
        ],
    },
    Group {
        title: "File e backup",
        note: None,
        events: &[
            used("file.nel-cestino", "Elemento spostato nel cestino"),
            used("file.cestino-svuotato", "Cestino svuotato"),
            used("file.backup-completato", "Backup completato"),
            used("file.backup-fallito", "Backup fallito"),
        ],
    },
    Group {
        title: "Aggiornamenti",
        note: None,
        events: &[
            future("aggiornamenti.disponibile", "Aggiornamento disponibile"),
            used(
                "aggiornamenti.completato",
                "Aggiornamento di sistema completato",
            ),
            used("aggiornamenti.fallito", "Aggiornamento fallito"),
        ],
    },
    Group {
        title: "Interfaccia",
        note: None,
        events: &[
            used("interfaccia.finestra-aperta", "Apertura finestra"),
            used("interfaccia.finestra-chiusa", "Chiusura finestra"),
            used(
                "interfaccia.finestra-massimizzata",
                "Massimizzazione finestra",
            ),
            used(
                "interfaccia.finestra-minimizzata",
                "Minimizzazione finestra",
            ),
            used("interfaccia.menu-aperto", "Apertura menu"),
            used("interfaccia.volume", "Modifica volume"),
            used("interfaccia.schermata", "Screenshot completato"),
        ],
    },
];

/// Eventi con la loro posizione, che ne identifica i componenti.
fn events() -> impl Iterator<Item = (u32, &'static Event)> {
    (0..).zip(EVENTS.iter().flat_map(|group| group.events))
}

impl Sounds {
    /// Assente se il servizio non conosce l'evento.
    fn is_enabled(&self, event: &Event) -> Option<bool> {
        let mut events = self.events.iter();
        events.find_map(|(id, is_enabled)| (id == event.id).then_some(*is_enabled))
    }

    fn is_replaced(&self, event: &Event) -> bool {
        self.replaced.iter().any(|id| id == event.id)
    }
}

impl Settings {
    #[must_use]
    pub fn sounds(&self) -> Option<&Sounds> {
        self.sounds.as_ref()
    }

    pub(crate) fn read_sounds(&mut self) {
        match self.services.sounds() {
            Ok(sounds) => self.sounds = Some(sounds),
            Err(problem) => {
                self.sounds = None;
                self.problem = Some(problem);
            }
        }
    }

    fn change_sounds(&mut self, request: &Request<'_>) {
        self.problem = self.services.change_sounds(request).err();
        // Cambiare un evento può cambiare anche il profilo.
        self.read_sounds();
    }

    /// Fa scegliere un file per un evento, oppure torna al suono originale.
    fn replace_sound(&mut self, event: &'static Event) {
        let is_replaced = self.sounds.as_ref();
        if is_replaced.is_some_and(|sounds| sounds.is_replaced(event)) {
            self.change_sounds(&Request::Restore(event.id));
            return;
        }
        self.problem = None;
        let Some(wanted) = wanted() else {
            return;
        };
        match self.services.choose_file(&wanted) {
            Ok(()) => self.replacing = Some(event.id),
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Usa il file appena scelto dall'utente. Restituisce vero se ha deciso.
    pub(crate) fn work_on_replaced_sound(&mut self) -> bool {
        let Some(chosen) = self.services.chosen_file() else {
            return false;
        };
        if let (Some(id), Some(file)) = (self.replacing.take(), chosen) {
            self.problem = self.services.replace_sound(id, &file.content).err();
            self.read_sounds();
        }
        true
    }

    /// Restituisce vero se è cambiato.
    pub(crate) fn read_computer_volume(&mut self) -> bool {
        let volume = self.services.volume();
        self.computer_volume.read_at = Some(Instant::now());
        std::mem::replace(&mut self.computer_volume.volume, volume) != volume
    }

    pub(crate) fn change_computer_volume(&mut self, value: f32) {
        if let Some(volume) = self.computer_volume.volume {
            self.want_volume(Volume::new(level(value), volume.is_muted));
        }
    }

    fn want_volume(&mut self, wanted: Option<Volume>) {
        // Trascinare un cursore produce molti valori uguali.
        let Some(wanted) = wanted.filter(|wanted| Some(*wanted) != self.computer_volume.volume)
        else {
            return;
        };
        self.problem = None;
        if self.services.set_volume(wanted).is_none() {
            let text = "Il volume non è cambiato: il servizio audio non risponde.";
            self.problem = Some(text.into());
        }
        self.read_computer_volume();
    }

    /// Quanto manca alla prossima lettura, se la pagina è aperta.
    pub(crate) fn volume_pause(&self) -> Option<Duration> {
        let read_at = self.computer_volume.read_at?;
        (self.page == Page::Sounds).then(|| REFRESH.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_volume(&mut self) -> bool {
        self.volume_pause().is_some_and(|pause| pause.is_zero()) && self.read_computer_volume()
    }

    fn show_computer_volume(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let Some(volume) = self.computer_volume.volume else {
            return vec![caption(
                "Il volume del computer non è disponibile: manca un'uscita audio, o il suo servizio non risponde.",
            )];
        };
        let level = volume.level();
        let slider = Node::slider(
            COMPUTER_VOLUME,
            "Tutto il computer",
            f32::from(level) / 100.0,
        )
        .value_text(format!("{level}%"));
        vec![
            adjust("Tutto il computer", slider, theme, width),
            Node::switch(COMPUTER_MUTE, "Silenzia tutto", volume.is_muted),
        ]
    }

    pub(crate) fn change_volume(&mut self, value: f32) {
        let Some(sounds) = &self.sounds else {
            return;
        };
        let volume = Volume::new(level(value), sounds.volume.is_muted);
        // Trascinare un cursore produce molti valori uguali.
        if let Some(volume) = volume.filter(|volume| *volume != sounds.volume) {
            self.change_sounds(&Request::SetVolume(volume));
        }
    }

    /// Falso se il componente non è di questa pagina.
    pub(crate) fn activate_sound(&mut self, id: WidgetId) -> bool {
        if id == COMPUTER_MUTE {
            if let Some(volume) = self.computer_volume.volume {
                self.want_volume(Volume::new(volume.level(), !volume.is_muted));
            }
            return true;
        }
        let Some(sounds) = &self.sounds else {
            if id == RESET {
                self.problem = None;
                self.read_sounds();
            }
            return id == RESET;
        };
        let profile = (0..)
            .zip(PROFILES)
            .find(|(index, _)| id == PROFILE.item(*index));
        let sound = events().find(|(index, _)| id == SOUND.item(*index));
        let heard = events().find(|(index, _)| id == LISTEN.item(*index));
        let replaced = events().find(|(index, _)| id == REPLACE.item(*index));
        if let Some((_, (profile, _))) = profile {
            self.change_sounds(&Request::SetProfile(profile));
        } else if let Some((_, event)) = sound {
            let is_enabled = sounds.is_enabled(event) != Some(true);
            self.change_sounds(&Request::SetEnabled {
                id: event.id,
                is_enabled,
            });
        } else if let Some((_, event)) = heard {
            self.problem = self.services.listen(event.id).err();
        } else if let Some((_, event)) = replaced {
            self.replace_sound(event);
        } else if id == MUTE {
            let Volume { is_muted, .. } = sounds.volume;
            if let Some(volume) = Volume::new(sounds.volume.level(), !is_muted) {
                self.change_sounds(&Request::SetVolume(volume));
            }
        } else if id == RESET || id == CANCEL {
            self.is_resetting_sounds = id == RESET;
        } else if id == CONFIRM {
            self.is_resetting_sounds = false;
            self.change_sounds(&Request::Reset);
        } else {
            return false;
        }
        true
    }

    pub(crate) fn show_sounds(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let mut volumes = vec![heading("Volume")];
        volumes.extend(self.show_computer_volume(theme, width));
        let Some(sounds) = &self.sounds else {
            return vec![
                group(volumes),
                Node::paragraph("I suoni di sistema non sono disponibili.", TextRole::Body),
                Node::row([Node::button(RESET, "Riprova", ButtonStyle::Primary)]),
            ];
        };
        let level = sounds.volume.level();
        let profiles = (0..).zip(PROFILES).map(|(index, (profile, name))| {
            Node::radio(PROFILE.item(index), name, profile == sounds.profile)
        });
        volumes.extend([
            adjust(
                "Suoni di sistema",
                Node::slider(VOLUME, "Suoni di sistema", f32::from(level) / 100.0)
                    .value_text(format!("{level}%")),
                theme,
                width,
            ),
            Node::switch(MUTE, "Silenzia i suoni di sistema", sounds.volume.is_muted),
            caption("Il volume dei suoni di sistema non cambia musica e video."),
        ]);
        let mut nodes = vec![
            group(volumes),
            group([
                heading("Profilo"),
                arrange(profiles.collect(), theme, width),
                caption(
                    "Senza nessuno collegato, anche all'avvio, valgono le scelte dell'ultimo utente.",
                ),
                caption(
                    "Con la nota accanto a un suono puoi usare un tuo file WAV. La freccia rimette l'originale.",
                ),
            ]),
        ];
        let mut index = 0;
        for part in EVENTS {
            let numbers = index..;
            index += part.events.len() as u32;
            nodes.push(show_group(part, numbers.zip(part.events), sounds));
        }
        nodes.extend(if self.is_resetting_sounds {
            vec![
                Node::paragraph(
                    "Vuoi perdere le tue scelte sui suoni, compresi quelli che hai sostituito?",
                    TextRole::Body,
                ),
                Node::row([
                    Node::button(CONFIRM, "Ripristina", ButtonStyle::Primary),
                    Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                ])
                .gap(base::SPACE_2),
            ]
        } else {
            vec![reset()]
        });
        nodes
    }
}

/// Eventi di un gruppo, per ultimi quelli che il sistema non segnala ancora.
fn show_group(
    part: &Group,
    events: impl Iterator<Item = (u32, &'static Event)>,
    sounds: &Sounds,
) -> Node {
    let (used, future): (Vec<_>, Vec<_>) = events.partition(|(_, event)| event.is_used);
    let show = |(index, event): (u32, &Event)| {
        let is_enabled = sounds.is_enabled(event)?;
        Some(
            Node::row([
                Node::switch(SOUND.item(index), event.name, is_enabled),
                Node::icon_button(
                    LISTEN.item(index),
                    "volume",
                    format!("Ascolta: {}", event.name),
                ),
                if sounds.is_replaced(event) {
                    let name = format!("Torna al suono originale: {}", event.name);
                    Node::icon_button(REPLACE.item(index), "refresh", name)
                } else {
                    let name = format!("Usa un tuo file: {}", event.name);
                    Node::icon_button(REPLACE.item(index), "music", name)
                },
            ])
            .gap(base::SPACE_2),
        )
    };
    let mut nodes = vec![heading(part.title)];
    nodes.extend(used.into_iter().filter_map(show));
    if !future.is_empty() {
        nodes.push(caption("Non ancora in uso:"));
    }
    nodes.extend(future.into_iter().filter_map(show));
    nodes.extend(part.note.map(caption));
    group(nodes)
}
