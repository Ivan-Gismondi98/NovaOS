//! Profili di interazione salvati, nella pagina "Interazione e gesti".
//!
//! Un profilo è un file di testo in `Documenti/Profili`. Per portarlo altrove si copia: non serve un'esportazione. Prima
//! di usarlo si vede che cosa cambia, perché può venire da un'altra persona.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write as _};
use std::path::Path;

use nova_interaction::Operation;
use nova_preferences::{Gestures, MAX_TEXT, ProfileError};
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::account::{done, field};
use crate::gestures;
use crate::pages::{caption, group, heading};
use crate::shortcuts;
use crate::{Page, Settings};

const OPEN: WidgetId = WidgetId::new("profili-salvati");
const PROFILE: WidgetId = WidgetId::new("profilo-salvato");
pub const PROFILE_NAME: WidgetId = WidgetId::new("nome-profilo");
const SAVE: WidgetId = WidgetId::new("salva-profilo");
const USE: WidgetId = WidgetId::new("usa-profilo");
const BACK: WidgetId = WidgetId::new("profili-indietro");

const EXTENSION: &str = "txt";
/// Caratteri di un nome.
const MAX_NAME: usize = 40;
/// Oltre, l'elenco non si scorre più con comodità.
const MAX_SHOWN: usize = 50;
/// Come [`rusty-shot`](../../rusty-shot/src/save.rs): RustyFiles non mostra i file con questo nome ed elimina quelli
/// rimasti dopo uno spegnimento.
const PARTIAL: &str = ".rustyfiles-incompleto-profilo";

const UNREADABLE: &str = "La cartella dei profili non si può leggere.";
const NOT_SAVED: &str = "Il profilo non è stato salvato: il disco può essere pieno.";

#[derive(Default)]
pub(crate) struct Profiles {
    is_open: bool,
    names: Vec<String>,
    name: TextEdit,
    error: Option<String>,
    is_saved: bool,
    /// Il profilo che l'utente sta guardando, con ciò che si avrebbe usandolo o il motivo per cui non si può.
    chosen: Option<(String, Result<Gestures, String>)>,
}

/// Identifica un profilo salvato, dalla posizione nell'elenco.
#[must_use]
pub fn saved_profile_id(index: u32) -> WidgetId {
    PROFILE.item(index)
}

/// I nomi dei profili di una cartella, in ordine alfabetico.
pub fn list_profiles(folder: &Path) -> Result<Vec<String>, String> {
    let entries = fs::read_dir(folder).map_err(|_| UNREADABLE)?;
    let names = entries.flatten().filter_map(|entry| {
        let path = entry.path();
        let is_profile = entry.file_type().is_ok_and(|kind| kind.is_file())
            && path.extension().is_some_and(|text| text == EXTENSION);
        let name = path.file_stem()?.to_str()?;
        (is_profile && !name.starts_with('.')).then(|| name.to_owned())
    });
    let mut names: Vec<String> = names.collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names.truncate(MAX_SHOWN);
    Ok(names)
}

pub fn read_profile(folder: &Path, name: &str) -> Result<String, String> {
    let file = folder.join(format!("{name}.{EXTENSION}"));
    // Un file enorme non va letto per scoprire che non è un profilo.
    match fs::metadata(&file) {
        Ok(data) if data.len() > MAX_TEXT as u64 => {
            return Err("Il file è troppo lungo per essere un profilo.".into());
        }
        Ok(_) => {}
        Err(_) => return Err("Il profilo non c'è più.".into()),
    }
    fs::read_to_string(&file).map_err(|error| match error.kind() {
        ErrorKind::InvalidData => "Il file non contiene testo.".into(),
        _ => "Il profilo non si può leggere.".into(),
    })
}

/// Salva un profilo nuovo. Uno che esiste già non viene sostituito, e uno scritto solo in parte non compare.
pub fn save_profile(folder: &Path, name: &str, text: &str) -> Result<(), String> {
    let write = || -> io::Result<bool> {
        let target = folder.join(format!("{name}.{EXTENSION}"));
        if fs::exists(&target)? {
            return Ok(false);
        }
        let partial = folder.join(PARTIAL);
        let mut file = File::create(&partial)?;
        let written = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&partial, &target))
            // Senza, il nome nuovo può perdersi se il computer si spegne.
            .and_then(|()| File::open(folder)?.sync_all());
        if written.is_err() {
            // Lo spazio serve a chi riprova.
            let _ = fs::remove_file(&partial);
        }
        written.map(|()| true)
    };
    match write() {
        Ok(true) => Ok(()),
        Ok(false) => Err("C'è già un profilo con questo nome.".into()),
        Err(_) => Err(NOT_SAVED.into()),
    }
}

/// Il nome di un file valido in ogni filesystem.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name
            .chars()
            .all(|letter| letter.is_alphanumeric() || " -".contains(letter))
}

/// Che cosa cambierebbe, una frase per ogni scelta. `title` è il nome di un'applicazione per l'utente.
fn differences(now: &Gestures, new: &Gestures, title: impl Fn(&str) -> String) -> Vec<String> {
    let mut found = Vec::new();
    let mut compare = |name: String, now: String, new: String| {
        if now != new {
            found.push(format!("{name}: {new}. Adesso: {now}."));
        }
    };
    let switch = |is_on| if is_on { "acceso" } else { "spento" }.to_owned();
    compare(
        "Profilo di partenza".into(),
        gestures::preset_name(now.preset()).into(),
        gestures::preset_name(new.preset()).into(),
    );
    compare(
        "Scorrimento naturale".into(),
        switch(now.natural_scroll()),
        switch(new.natural_scroll()),
    );
    compare(
        "Tempo del doppio clic".into(),
        gestures::seconds(now.double_click()),
        gestures::seconds(new.double_click()),
    );
    for click in Gestures::title_clicks() {
        let operation = |choices: &Gestures| choices.title_operation(click).label().to_owned();
        compare(gestures::name(click), operation(now), operation(new));
    }
    compare(
        "Pressione prolungata sul dock e sulla barra".into(),
        now.press_operation().label().into(),
        new.press_operation().label().into(),
    );
    compare(
        "Tempo della pressione prolungata".into(),
        gestures::seconds(now.press_time()),
        gestures::seconds(new.press_time()),
    );
    let ((longer, more), (new_longer, new_more)) = (now.longer_press(), new.longer_press());
    compare(
        "Continuando a premere".into(),
        longer.label().into(),
        new_longer.label().into(),
    );
    compare(
        "Tempo in più".into(),
        gestures::seconds(more),
        gestures::seconds(new_more),
    );
    for gesture in Gestures::swipes() {
        let operation = |choices: &Gestures| choices.operation(gesture).label().to_owned();
        compare(gestures::name(gesture), operation(now), operation(new));
    }
    let mut applications: Vec<_> = [now.applications(), new.applications()].concat();
    applications.sort_unstable();
    applications.dedup_by_key(|(application, _)| *application);
    for (application, _) in applications {
        for gesture in Gestures::swipes() {
            let operation = |choices: &Gestures| {
                let own = choices.own_operation(application, gesture);
                own.map_or("come altrove", Operation::label).to_owned()
            };
            let name = format!("{} in {}", gestures::name(gesture), title(application));
            compare(name, operation(now), operation(new));
        }
    }
    for operation in Gestures::shortcuts() {
        compare(
            format!("Scorciatoia di «{}»", operation.label()),
            shortcuts::name(now.shortcut(operation)),
            shortcuts::name(new.shortcut(operation)),
        );
    }
    found
}

fn reason(error: ProfileError) -> String {
    match error {
        ProfileError::Line(line) => format!("La riga {line} non è valida."),
        ProfileError::Whole => {
            "Il file è troppo lungo, oppure assegna la stessa combinazione a due operazioni.".into()
        }
    }
}

/// Apre l'elenco dei profili salvati.
pub(crate) fn open_button() -> Node {
    Node::row([Node::button(
        OPEN,
        "Profili salvati",
        ButtonStyle::Secondary,
    )])
}

impl Settings {
    /// `None` se l'utente non sta guardando i profili salvati.
    pub(crate) fn show_profiles(
        &self,
        gestures: &Gestures,
        theme: &ResolvedTheme,
    ) -> Option<Vec<Node>> {
        let profiles = &self.profiles;
        if !profiles.is_open {
            return None;
        }
        if let Some((name, choices)) = &profiles.chosen {
            let title = |application: &str| self.title_of(application);
            return Some(show_profile(name, gestures, choices, title));
        }
        let mut rows = vec![heading("Profili salvati")];
        if profiles.names.is_empty() {
            rows.push(caption("Non ne hai ancora."));
        }
        rows.extend((0..).zip(&profiles.names).map(|(index, name)| {
            Node::row([
                Node::button(PROFILE.item(index), name.as_str(), ButtonStyle::Secondary)
                    .width(Length::Fill),
            ])
        }));
        rows.push(caption(
            "Ogni profilo è un file nella cartella Profili dei tuoi documenti. Con RustyFiles lo rinomini, lo elimini o lo \
             copi su un altro computer, nella stessa cartella.",
        ));
        let save = vec![
            heading("Salva le scelte di adesso"),
            field(
                PROFILE_NAME,
                "Nome del profilo",
                &profiles.name,
                profiles.error.clone(),
                theme.text_scale.factor(),
            ),
            Node::row([Node::button(SAVE, "Salva", ButtonStyle::Secondary)]),
            if profiles.is_saved {
                done("Il profilo è salvato.")
            } else {
                caption(
                    "Contiene gesti, clic, pressione prolungata, scorrimento e scorciatoie. Durata delle \
                     pressioni, movimento tollerato e gesti semplici restano tuoi con qualsiasi profilo.",
                )
            },
        ];
        Some(vec![
            group(rows),
            group(save),
            Node::row([Node::button(BACK, "Fatto", ButtonStyle::Primary)]),
        ])
    }

    fn read_profiles(&mut self) {
        match self.services.profiles() {
            Ok(names) => self.profiles.names = names,
            Err(problem) => self.problem = Some(problem),
        }
    }

    fn save_profile(&mut self) {
        let Some(gestures) = &self.gestures else {
            return;
        };
        let name = self.profiles.name.text().trim();
        let result = if is_name(name) {
            self.services.save_profile(name, &gestures.to_profile())
        } else {
            Err("Usa da 1 a 40 lettere, cifre, spazi o trattini.".into())
        };
        self.profiles.is_saved = result.is_ok();
        self.profiles.error = result.err();
        if self.profiles.is_saved {
            self.profiles.name = TextEdit::default();
            self.read_profiles();
        }
    }

    fn choose_profile(&mut self, index: usize) {
        let (Some(name), Some(gestures)) = (self.profiles.names.get(index), &self.gestures) else {
            return;
        };
        let choices = self
            .services
            .read_profile(name)
            .and_then(|text| gestures.with_profile(&text).map_err(reason));
        self.profiles.chosen = Some((name.clone(), choices));
        self.scroll = 0.0;
    }

    fn use_profile(&mut self) {
        let Some((_, Ok(choices))) = &self.profiles.chosen else {
            return;
        };
        let text = choices.to_string();
        // La prima riga è la versione, che una modifica non indica.
        let changes = text.split_once('\n').map_or("", |(_, rest)| rest);
        if self.change_gestures(changes) {
            self.profiles = Profiles::default();
            self.scroll = 0.0;
        }
    }

    /// Falso se l'azione non riguarda i profili salvati.
    pub(crate) fn act_on_profiles(&mut self, action: &Action) -> bool {
        if self.page != Page::Gestures {
            return false;
        }
        if let Action::Edit(PROFILE_NAME, command) = action {
            let is_full = self.profiles.name.text().chars().count() >= MAX_NAME;
            if !(matches!(command, EditCommand::Insert(_)) && is_full) {
                self.profiles.name.apply(*command);
            }
            self.profiles.error = None;
            self.profiles.is_saved = false;
            return true;
        }
        let id = match action {
            Action::Submit(PROFILE_NAME) => SAVE,
            Action::Activate(id) => *id,
            _ => return false,
        };
        if id == OPEN {
            self.profiles.is_open = true;
            self.scroll = 0.0;
            self.read_profiles();
        } else if id == SAVE {
            self.save_profile();
        } else if id == USE {
            self.use_profile();
        } else if id == BACK {
            // Dal profilo all'elenco, dall'elenco alla pagina.
            if self.profiles.chosen.take().is_none() {
                self.profiles = Profiles::default();
            }
            self.scroll = 0.0;
        } else if let Some(index) =
            (0..self.profiles.names.len()).find(|index| id == PROFILE.item(*index as u32))
        {
            self.choose_profile(index);
        } else {
            return false;
        }
        true
    }
}

/// Che cosa cambia usando un profilo.
fn show_profile(
    name: &str,
    gestures: &Gestures,
    choices: &Result<Gestures, String>,
    title: impl Fn(&str) -> String,
) -> Vec<Node> {
    let mut rows = vec![heading(name)];
    let is_usable = match choices {
        Ok(choices) => {
            let differences = differences(gestures, choices, title);
            let is_new = !differences.is_empty();
            rows.push(caption(if is_new {
                "Se lo usi, cambia questo:"
            } else {
                "È uguale alle scelte di adesso."
            }));
            rows.extend(differences.into_iter().map(caption));
            is_new
        }
        Err(problem) => {
            rows.push(caption(format!("Non si può usare. {problem}")));
            false
        }
    };
    vec![
        group(rows),
        Node::row([
            Node::button(USE, "Usa questo profilo", ButtonStyle::Primary).disabled(!is_usable),
            Node::button(BACK, "Annulla", ButtonStyle::Secondary),
            Node::spacer().height(Length::Content),
        ])
        .gap(base::SPACE_2),
    ]
}
