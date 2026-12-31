//! Pagina "Applicazioni e permessi": permessi, installazione da un file e rimozione.

use std::time::{Duration, Instant};

use nova_app_manifest::{Kind, Manifest, Platform, Version};
use nova_package::{PublicKey, is_successor};
use nova_package_protocol::{Application, Refusal};
use nova_permissions::{Profile, Rule, rule};
use nova_ui::core::{Action, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::{ResolvedTheme, base};

use crate::pages::{caption, fact, group, heading, permission_id};
use crate::updates::{InstallError, Installation, REFRESH, show_installation};
use crate::{Entry, Grant, Page, Settings};

const CHOOSE: WidgetId = WidgetId::new("scegli-applicazione");
const INSTALL: WidgetId = WidgetId::new("installa-applicazione");
const CANCEL: WidgetId = WidgetId::new("annulla-applicazione");
const STOP: WidgetId = WidgetId::new("ferma-applicazione");
const REMOVE: WidgetId = WidgetId::new("rimuovi-applicazione");
const CONFIRM: WidgetId = WidgetId::new("conferma-rimozione");

/// Applicazione scelta dall'utente. La firma è corretta, il contenuto non è ancora controllato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageFile {
    pub name: String,
    pub length: u64,
    /// Chi l'ha firmata.
    pub key: PublicKey,
    pub manifest: Manifest,
}

pub type PackageError = InstallError<Refusal>;

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assenti se il servizio dei pacchetti non risponde.
    installed: Option<Vec<Application>>,
    is_choosing: bool,
    file: Option<PackageFile>,
    /// Byte copiati, mentre l'installazione è in corso.
    copied: Option<u64>,
    read_at: Option<Instant>,
    /// Identificativo dell'applicazione che l'utente vuole rimuovere.
    removing: Option<String>,
    /// Che cosa è appena riuscito.
    done: Option<String>,
}

/// Che cosa cambia installando un file.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    First,
    /// Sostituisce questa versione, con la stessa firma.
    Replaces(Version),
    /// Come [`Self::Replaces`], con una firma nuova che la precedente ha autorizzato.
    Succeeds(Version),
}

/// Lo decide il servizio, che conosce anche chi aveva pubblicato le applicazioni rimosse: qui si anticipa ciò che si
/// può sapere prima della password.
fn change(file: &PackageFile, installed: &[Application]) -> Result<Change, PackageError> {
    let name = &file.manifest.name;
    let Some(old) = installed.iter().find(|old| old.name == *name) else {
        return Ok(Change::First);
    };
    let is_known = old.key.is_none_or(|key| key == file.key);
    let is_allowed = |key: PublicKey| is_successor(&file.manifest, &file.key, &key);
    if !is_known && !old.key.is_some_and(is_allowed) {
        return Err(PackageError::Refused(Refusal::Publisher));
    }
    if old.version > file.manifest.version {
        return Err(PackageError::Refused(Refusal::Older(old.version)));
    }
    Ok(if is_known {
        Change::Replaces(old.version)
    } else {
        Change::Succeeds(old.version)
    })
}

/// L'inizio della chiave, che basta a confrontarla con quella pubblicata dall'autore.
fn signature(key: &PublicKey) -> String {
    let text = key.to_string();
    let groups = text.as_bytes().chunks(4).take(4);
    let groups: Vec<_> = groups.map(String::from_utf8_lossy).collect();
    groups.join(" ")
}

impl Settings {
    /// Nome per l'utente di un'applicazione installata, o il suo identificativo.
    fn entry_title(&self, name: &str) -> String {
        let mut entries = self.applications.iter();
        let found = entries.find(|entry| entry.name == name);
        found.map_or_else(|| name.into(), |entry| entry.title.clone())
    }

    /// Che cosa contiene il file scelto.
    fn file_kind(&self) -> Kind {
        let file = self.packages.file.as_ref();
        file.map_or(Kind::Application, |file| file.manifest.kind)
    }

    fn explain_package(&self, error: PackageError) -> String {
        match error {
            PackageError::Format | PackageError::Refused(Refusal::Package) => {
                "Questo file non va bene: non è un'applicazione per NOVA OS, o è stato alterato.".into()
            }
            PackageError::Refused(Refusal::System(version)) => {
                format!("Questa applicazione richiede NOVA OS {version} o successivo.")
            }
            PackageError::Refused(Refusal::Processor(processor)) => format!(
                "Questa applicazione è per i computer con un processore {}, e questo ne ha uno diverso.",
                processor.title()
            ),
            PackageError::Refused(Refusal::Publisher) if self.file_kind() == Kind::Fonts => {
                "Questi caratteri non vengono dal progetto NOVA OS, il solo che li può pubblicare. Non si possono installare."
                    .into()
            }
            PackageError::Refused(Refusal::Publisher) if self.file_kind() == Kind::Model => {
                "Questo modello non viene dal progetto NOVA OS, il solo che ne può pubblicare. Non si può installare."
                    .into()
            }
            PackageError::Refused(Refusal::Publisher) => {
                "Questa applicazione porta il nome di una già usata su questo computer, ma l'ha firmata qualcun altro. \
                 Non si può installare."
                    .into()
            }
            PackageError::Refused(Refusal::Older(version)) => {
                format!("È già installata la {version}, più recente.")
            }
            PackageError::Refused(Refusal::Missing(name)) => format!(
                "Prima serve un'altra applicazione, «{name}», in una versione adatta."
            ),
            PackageError::Refused(Refusal::Needed(name)) => {
                format!("«{}» ne ha bisogno così com'è.", self.entry_title(&name))
            }
            PackageError::Refused(Refusal::NotFound) => {
                "Questa applicazione non è più installata.".into()
            }
            PackageError::Refused(Refusal::Limit) => {
                "Ci sono troppe applicazioni: rimuovine una.".into()
            }
            PackageError::Refused(Refusal::Full) => {
                "Lo spazio sul disco non basta per questa applicazione.".into()
            }
            PackageError::Refused(Refusal::Busy) => {
                "Un altro amministratore sta installando un'applicazione. Riprova tra poco.".into()
            }
            PackageError::Unreadable => {
                "Il file non si legge più: il disco può essere stato tolto. L'installazione è annullata.".into()
            }
            PackageError::Expired => "Il permesso è scaduto: riscrivi la password".into(),
            PackageError::Stopped => "Installazione annullata. Nulla è cambiato.".into(),
            PackageError::Refused(Refusal::Denied | Refusal::Request | Refusal::Unavailable)
            | PackageError::Unavailable => {
                "L'operazione non è riuscita. Riprova tra poco.".into()
            }
        }
    }

    pub(crate) fn open_applications(&mut self) {
        self.packages.removing = None;
        self.packages.done = None;
        self.read_packages();
        // Serve a sapere se è un amministratore, e toglie le password scritte altrove.
        self.open_account();
    }

    fn read_packages(&mut self) {
        self.applications = self.services.applications();
        self.packages.installed = self.services.packages();
    }

    /// Lascia il file scelto. Un'installazione in corso continua anche a pagina chiusa.
    pub(crate) fn leave_package(&mut self) {
        if self.packages.copied.is_none() && self.packages.file.take().is_some() {
            self.services.forget_package();
        }
    }

    pub(crate) fn show_applications(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let packages = &self.packages;
        if let (Some(file), Some(copied)) = (&packages.file, packages.copied) {
            let name = format!("«{}»", file.manifest.title);
            return vec![show_installation(&name, copied, file.length, STOP)];
        }
        if let Some(file) = &packages.file {
            return self.show_package(file, theme);
        }
        if let Some(name) = &packages.removing {
            return self.show_removal(name, theme);
        }
        let mut nodes = Vec::new();
        if let Some(done) = &packages.done {
            nodes.push(
                Node::row([
                    Node::icon("check", 20.0),
                    Node::paragraph(done.as_str(), TextRole::Body),
                ])
                .gap(base::SPACE_2),
            );
        }
        if packages.installed.is_some() {
            nodes.push(self.show_package_source());
        }
        nodes.push(caption(
            "Un permesso cambiato vale dal prossimo avvio dell'applicazione.",
        ));
        let applications = self.applications.iter().enumerate();
        nodes.extend(applications.map(|(number, entry)| self.show_application(number, entry)));
        if self.applications.is_empty() {
            nodes.push(Node::paragraph(
                "Non ci sono applicazioni installate.",
                TextRole::Body,
            ));
        }
        nodes
    }

    fn show_package_source(&self) -> Node {
        let mut nodes = vec![heading("Installa un'applicazione da un file")];
        if self.is_administrator() {
            nodes.push(caption(
                "Il file ha un nome che finisce in .nova e può stare su una chiavetta.",
            ));
            nodes.push(Node::row([Node::button(
                CHOOSE,
                "Scegli il file",
                ButtonStyle::Secondary,
            )
            .disabled(self.packages.is_choosing)]));
        } else {
            nodes.push(caption(
                "Solo un amministratore può installare e rimuovere applicazioni.",
            ));
        }
        group(nodes)
    }

    fn show_application(&self, number: usize, entry: &Entry) -> Node {
        let installed = self.packages.installed.iter().flatten();
        let installed = installed
            .into_iter()
            .find(|installed| installed.name == entry.name);
        let mut nodes = vec![heading(&entry.title)];
        if let Some(installed) = installed {
            nodes.push(caption(format!("Versione {}", installed.version)));
        }
        let kind = installed.map(|installed| installed.kind);
        if kind == Some(Kind::Fonts) {
            nodes.push(caption("Caratteri per tutte le applicazioni."));
        } else if kind == Some(Kind::Model) {
            nodes.push(caption("Modello per l'intelligenza artificiale."));
        } else if entry.permissions.is_empty() {
            nodes.push(caption("Non chiede permessi."));
        }
        if kind == Some(Kind::Service) {
            nodes.push(caption(
                "Lavora per le applicazioni che lo richiedono: si avvia con loro e non si apre da solo.",
            ));
        }
        for (index, permission) in entry.permissions.iter().enumerate() {
            let is_allowed = permission.grant == Grant::Allowed;
            let name = permission.resource.title();
            let switch = Node::switch(permission_id(number, index), name, is_allowed)
                .disabled(permission.grant == Grant::SessionOnly);
            nodes.push(switch);
            let reason = match permission.grant {
                Grant::SessionOnly => {
                    format!(
                        "{} Si concede solo quando l'applicazione lo chiede.",
                        permission.reason
                    )
                }
                Grant::Undecided => format!("{} Non hai ancora scelto.", permission.reason),
                Grant::Allowed | Grant::Denied => permission.reason.clone(),
            };
            nodes.push(caption(reason));
        }
        if installed.is_some() && self.is_administrator() {
            let name = format!("Rimuovi {}…", entry.title);
            nodes.push(Node::row([Node::button(
                REMOVE.item(number as u32),
                name,
                ButtonStyle::Secondary,
            )]));
        }
        group(nodes)
    }

    fn show_package(&self, file: &PackageFile, theme: &ResolvedTheme) -> Vec<Node> {
        let manifest = &file.manifest;
        let installed = self.packages.installed.as_deref().unwrap_or_default();
        let change = change(file, installed);
        let version = match &change {
            Ok(Change::Replaces(old) | Change::Succeeds(old)) if *old != manifest.version => {
                format!("{}, al posto della {old}", manifest.version)
            }
            _ => manifest.version.to_string(),
        };
        let mut facts = vec![heading("Controlla prima di installare")];
        facts.extend([
            fact(
                match manifest.kind {
                    Kind::Application => "Applicazione",
                    Kind::Fonts => "Caratteri",
                    Kind::Model => "Modello",
                    Kind::Service => "Servizio",
                },
                &manifest.title,
            ),
            fact("Versione", &version),
            fact("Editore dichiarato", &manifest.publisher),
            fact("Firma", &signature(&file.key)),
            fact("File", &file.name),
            fact("Grandezza", &size(file.length)),
        ]);
        if manifest.platform == Platform::Linux {
            facts.push(fact("Tipo", "Programma per Linux"));
        }
        if let Some(memory) = manifest.memory {
            let most = size(u64::from(memory) << 20);
            facts.push(fact("Memoria", &format!("Può usarne fino a {most}")));
        }
        if manifest.uses_engine {
            facts.push(fact(
                "Pagine web",
                "Contiene un motore isolato, senza rete né documenti",
            ));
        }
        if !manifest.description.is_empty() {
            facts.push(caption(manifest.description.as_str()));
        }
        let is_possible = change.is_ok();
        facts.push(caption(match change {
            Ok(Change::First) if manifest.kind == Kind::Model => {
                "Contiene solo dati, e nessun programma. Lo può usare ogni utente che accende l'intelligenza artificiale. \
                 Lo pubblica solo il progetto NOVA OS: la firma si controlla prima di installarlo."
                    .into()
            }
            Ok(Change::First) if manifest.kind == Kind::Fonts => {
                "Li ricevono tutte le applicazioni, per tutti gli utenti. Li pubblica solo il progetto NOVA OS: la firma \
                 si controlla prima di installarli."
                    .into()
            }
            Ok(Change::Replaces(_)) if !manifest.kind.is_program() => {
                "La firma è la stessa della versione installata.".into()
            }
            Ok(Change::First) => {
                "Il nome e l'editore li dichiara il file. La firma dice solo che nessuno l'ha alterato dopo l'autore: \
                 installa ciò che hai preso da qualcuno di cui ti fidi."
                    .into()
            }
            Ok(Change::Replaces(_)) => {
                "La firma è la stessa della versione installata. I dati dell'applicazione restano.".into()
            }
            Ok(Change::Succeeds(_)) => {
                "L'autore ha cambiato firma, e quella precedente lo conferma. I dati dell'applicazione restano.".into()
            }
            Err(error) => self.explain_package(error),
        }));
        let mut nodes = vec![group(facts)];
        if is_possible {
            if manifest.kind.is_program() {
                nodes.push(self.show_requests(manifest));
            }
            let purpose = match manifest.kind {
                Kind::Application => "installare un'applicazione",
                Kind::Fonts => "installare questi caratteri",
                Kind::Model => "installare questo modello",
                Kind::Service => "installare questo servizio",
            };
            nodes.extend(self.show_unlock(theme, purpose));
        }
        nodes.push(
            Node::row([
                Node::button(INSTALL, "Installa", ButtonStyle::Primary)
                    .disabled(!is_possible || !self.account.is_unlocked),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        );
        nodes
    }

    /// I permessi che l'applicazione chiederà. Di un aggiornamento dice quali non c'erano.
    fn show_requests(&self, manifest: &Manifest) -> Node {
        if manifest.permissions.is_empty() {
            return caption("Non chiede permessi.");
        }
        let mut entries = self.applications.iter();
        let old = entries.find(|entry| entry.name == manifest.name);
        let is_automatic = |permission: &nova_app_manifest::Permission| {
            rule(Profile::Standard, permission.resource) == Rule::Automatic
        };
        let who = if manifest.permissions.iter().any(is_automatic) {
            "Decide chi la usa, tranne dove è scritto altro."
        } else {
            "Installarla non concede nulla: lo decide chi la usa."
        };
        let mut nodes = vec![heading("Che cosa chiederà"), caption(who)];
        for permission in &manifest.permissions {
            let is_new = old.is_some_and(|old| {
                let mut known = old.permissions.iter();
                known.all(|known| known.resource != permission.resource)
            });
            let mark = if is_new { " (nuovo)" } else { "" };
            nodes.push(Node::paragraph(
                format!("{}{mark}", permission.resource.title()),
                TextRole::Body,
            ));
            nodes.push(caption(if is_automatic(permission) {
                format!(
                    "{} Concesso dall'inizio: ognuno può toglierlo in questa pagina.",
                    permission.reason
                )
            } else {
                permission.reason.clone()
            }));
        }
        group(nodes)
    }

    fn installed_kind(&self, name: &str) -> Kind {
        let mut installed = self.packages.installed.iter().flatten();
        let known = installed.find(|known| known.name == name);
        known.map_or(Kind::Application, |known| known.kind)
    }

    fn show_removal(&self, name: &str, theme: &ResolvedTheme) -> Vec<Node> {
        let kind = self.installed_kind(name);
        let mut nodes = vec![group([
            heading(&format!("Rimuovere «{}»?", self.entry_title(name))),
            caption(match kind {
                Kind::Application => {
                    "Nessun utente di questo computer potrà più aprirla. I documenti e i dati dell'applicazione restano: \
                     se la installi di nuovo li ritrova."
                }
                Kind::Service => {
                    "Nessun utente di questo computer potrà più usarlo. I suoi dati restano: se lo installi di nuovo li \
                     ritrova."
                }
                Kind::Fonts => "Le applicazioni già aperte li conservano finché non le chiudi.",
                Kind::Model => {
                    "Lo spazio sul disco torna libero. Nessun utente di questo computer potrà più usarlo, finché non lo \
                     installi di nuovo."
                }
            }),
        ])];
        let purpose = match kind {
            Kind::Application => "rimuovere un'applicazione",
            Kind::Fonts => "rimuovere questi caratteri",
            Kind::Model => "rimuovere questo modello",
            Kind::Service => "rimuovere questo servizio",
        };
        nodes.extend(self.show_unlock(theme, purpose));
        nodes.push(
            Node::row([
                Node::button(CONFIRM, "Rimuovi", ButtonStyle::Primary)
                    .disabled(!self.account.is_unlocked),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        );
        nodes
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_packages(&mut self, action: &Action) -> bool {
        let (Page::Applications, Action::Activate(id)) = (self.page, action) else {
            return false;
        };
        match *id {
            CHOOSE => {
                self.packages.done = None;
                self.problem = self.services.choose_package().err();
                self.packages.is_choosing = self.problem.is_none();
            }
            CANCEL => {
                self.leave_package();
                self.packages.removing = None;
                self.problem = None;
                self.scroll = 0.0;
            }
            INSTALL => self.install_package(),
            STOP => self.services.stop_package(),
            CONFIRM => self.remove_package(),
            id => {
                let mut numbers = 0..self.applications.len();
                let Some(number) = numbers.find(|number| id == REMOVE.item(*number as u32)) else {
                    return false;
                };
                self.packages.removing = Some(self.applications[number].name.clone());
                self.packages.done = None;
                self.problem = None;
                self.scroll = 0.0;
            }
        }
        true
    }

    fn install_package(&mut self) {
        if !self.account.is_unlocked || self.packages.copied.is_some() {
            return;
        }
        self.problem = None;
        match self.services.install_package() {
            Ok(()) => {
                self.scroll = 0.0;
                self.packages.copied = Some(0);
                self.packages.read_at = Some(Instant::now());
            }
            Err(PackageError::Expired) => self.lock_again(),
            Err(error) => self.end_package(Err(error)),
        }
    }

    fn end_package(&mut self, result: Result<(), PackageError>) {
        self.packages.copied = None;
        let problem = result.err().map(|error| self.explain_package(error));
        let file = self.packages.file.take();
        self.services.forget_package();
        self.scroll = 0.0;
        self.read_packages();
        self.packages.done = file.filter(|_| problem.is_none()).map(|file| {
            let Manifest { title, version, .. } = &file.manifest;
            match file.manifest.kind {
                Kind::Application => {}
                Kind::Service => {
                    return format!(
                        "Il servizio «{title}» {version} è installato. Si avvia con le applicazioni che lo richiedono."
                    );
                }
                Kind::Fonts => {
                    return format!(
                        "I caratteri «{title}» {version} sono installati. Li ricevono le applicazioni aperte da ora."
                    );
                }
                Kind::Model => {
                    return format!(
                        "Il modello «{title}» {version} è installato. Si usa dalla pagina «{}».",
                        Page::Intelligence.title()
                    );
                }
            }
            let place = if file.manifest.has_window() {
                " Si apre dal launcher."
            } else {
                ""
            };
            format!("«{title}» {version} è installata.{place}")
        });
        self.problem = problem;
    }

    fn remove_package(&mut self) {
        let Some(name) = self.packages.removing.clone() else {
            return;
        };
        if !self.account.is_unlocked {
            return;
        }
        let title = self.entry_title(&name);
        self.problem = None;
        match self.services.remove_package(&name) {
            Ok(()) => {
                self.packages.done = Some(match self.installed_kind(&name) {
                    Kind::Application => format!("«{title}» è stata rimossa."),
                    Kind::Fonts => format!("I caratteri «{title}» sono stati rimossi."),
                    Kind::Model => format!("Il modello «{title}» è stato rimosso."),
                    Kind::Service => format!("Il servizio «{title}» è stato rimosso."),
                });
            }
            Err(PackageError::Expired) => {
                self.lock_again();
                return;
            }
            Err(error) => self.problem = Some(self.explain_package(error)),
        }
        self.packages.removing = None;
        self.scroll = 0.0;
        self.read_packages();
    }

    /// Il file appena scelto. Restituisce vero se l'utente ha deciso.
    fn work_on_chosen_package(&mut self) -> bool {
        if !self.packages.is_choosing {
            return false;
        }
        let Some(chosen) = self.services.chosen_package() else {
            return false;
        };
        self.packages.is_choosing = false;
        // Nel frattempo l'utente può aver cambiato pagina, o cominciato a rimuovere un'applicazione.
        if self.page == Page::Applications && self.packages.removing.is_none() {
            self.scroll = 0.0;
            match chosen {
                Ok(file) => self.packages.file = file,
                Err(error) => self.problem = Some(self.explain_package(error)),
            }
        } else {
            self.services.forget_package();
        }
        true
    }

    /// Quanto manca alla prossima lettura dell'avanzamento, anche con un'altra pagina aperta.
    pub(crate) fn packages_pause(&self) -> Option<Duration> {
        self.packages.copied?;
        Some(REFRESH.saturating_sub(self.packages.read_at?.elapsed()))
    }

    pub(crate) fn work_on_packages(&mut self) -> bool {
        let is_chosen = self.work_on_chosen_package();
        if !self.packages_pause().is_some_and(|pause| pause.is_zero()) {
            return is_chosen;
        }
        self.packages.read_at = Some(Instant::now());
        match self.services.package_installation() {
            Installation::Running(copied) => self.packages.copied = Some(copied),
            Installation::Ended(result) => self.end_package(result),
        }
        true
    }
}
