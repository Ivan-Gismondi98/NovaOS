//! Riparazione di un'installazione che non si avvia, una correzione alla volta.
//!
//! Le correzioni sono quelle di `boot/nova-recovery`: si rifiutano se intanto il disco non è più quello esaminato.

use nova_boot_slots::Version;
use nova_recovery::{Damage, Losses};
use nova_ui::core::{ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::ResolvedTheme;

use crate::save::SAVE;
use crate::setup::{Drive, Screen, Setup};
use crate::unlock::UNLOCK;
use crate::view::{BACK, CONTINUE, MAX_LINES, RESTART, RING_SIZE, body, button, buttons, centered};

const CHECK: WidgetId = WidgetId::new("controlla-i-documenti");
const CONFIRM: WidgetId = WidgetId::new("conferma");
/// Una voce per ogni [`Fix`].
const FIX: WidgetId = WidgetId::new("correzione");

/// NOVA OS già presente su un disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Existing {
    /// La prima copia della tabella delle partizioni è danneggiata.
    pub is_table_damaged: bool,
    /// Versione che si avvia. Assente se il disco non lo dice più.
    pub active: Option<Version>,
    /// Versione a cui si può tornare.
    pub previous: Option<Version>,
    pub has_documents: bool,
    pub is_encrypted: bool,
    /// I documenti sono cifrati, e per copiarli o controllarli serve prima la frase.
    pub is_locked: bool,
    /// Versione che si trova sul supporto.
    pub available: Version,
}

/// Una correzione. Nessuna elimina dei documenti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// La tabella delle partizioni, dalla sua seconda copia.
    Table,
    /// Ciò che si può correggere nei documenti senza perdere nulla.
    Documents,
    /// Torna alla versione precedente.
    Previous,
    /// Reinstalla il sistema dal supporto.
    System,
}

impl Fix {
    const fn id(self) -> WidgetId {
        FIX.item(self as u32)
    }
}

/// Esito del controllo dei documenti.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Documents {
    pub problems: usize,
    /// Ciò che non si può recuperare del tutto, una riga ciascuno.
    pub losses: Vec<String>,
}

impl Documents {
    #[must_use]
    pub fn new(problems: usize, losses: &Losses) -> Self {
        let mut lines: Vec<_> = losses
            .list
            .iter()
            .map(|loss| format!("{loss}: {}", describe(&loss.damage)))
            .collect();
        if losses.is_partial {
            lines.push("Potrebbero essercene altri".into());
        }
        Self {
            problems,
            losses: lines,
        }
    }
}

fn describe(damage: &Damage) -> String {
    match damage {
        Damage::Content {
            size: Some(all),
            readable,
        } => format!("si leggono {} su {}", size(*readable), size(*all)),
        Damage::Content {
            size: None,
            readable,
        } => format!("si leggono {}", size(*readable)),
        Damage::Shared { .. } => "ha parti in comune con altri file".into(),
        Damage::Folder { names } => format!("cartella danneggiata, nomi leggibili: {names}"),
        Damage::Name => "resta solo il nome".into(),
        Damage::Attributes => "attributi non validi, il contenuto si legge".into(),
        Damage::Journal => "le ultime modifiche non sono complete".into(),
    }
}

/// Motivo per cui un controllo o una correzione non è riuscita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Il disco non è più quello esaminato. Non è cambiato.
    Changed,
    /// Non serve o non si può fare. Il disco non è cambiato.
    NotAllowed,
    /// Si perderebbe qualcosa. I documenti non sono cambiati.
    Losses,
    /// Il disco o il supporto non funziona: il lavoro può essersi fermato a metà.
    Disk,
    /// La frase non apre i documenti.
    Secret,
    /// Provare la frase richiede più memoria di quella libera.
    Memory,
    /// Non si riesce a scrivere sul disco USB. Il disco da riparare non è cambiato.
    Place,
}

pub(crate) const fn explain(trouble: Trouble) -> &'static str {
    match trouble {
        Trouble::Changed => {
            "Il disco non è più quello che hai visto, quindi non ho scritto nulla. Controlla di nuovo."
        }
        Trouble::NotAllowed => "Questa correzione qui non è possibile. Il disco non è cambiato.",
        Trouble::Losses => {
            "Correggere vorrebbe dire perdere qualcosa, quindi i documenti non sono cambiati."
        }
        Trouble::Disk => {
            "Il disco o il supporto non funziona come dovrebbe, e il lavoro si è fermato. Puoi riprovare."
        }
        Trouble::Secret => "Frase errata",
        Trouble::Memory => "La memoria del computer non basta",
        Trouble::Place => {
            "La copia non è finita: il disco USB è stato tolto, è pieno o non accetta altri file. I documenti qui non sono cambiati."
        }
    }
}

const fn done(fix: Fix) -> &'static str {
    match fix {
        Fix::Table => "La tabella delle partizioni è a posto.",
        Fix::Documents => "Problemi corretti: nessun documento è andato perso.",
        Fix::Previous => "Al prossimo avvio partirà la versione precedente.",
        Fix::System => "NOVA OS è reinstallato. Togli il supporto e riavvia.",
    }
}

fn number([major, minor, patch]: Version) -> String {
    format!("{major}.{minor}.{patch}")
}

impl Setup {
    fn existing(&self) -> Option<&Existing> {
        self.drive()?.existing.as_ref()
    }

    pub(crate) fn begin_repair(&mut self) {
        self.choose_broken();
        let focus = if self.chosen.is_some() {
            CONTINUE
        } else {
            BACK
        };
        self.show(Screen::Broken, focus);
    }

    /// Con una sola installazione non c'è nulla da scegliere.
    pub(crate) fn choose_broken(&mut self) {
        self.forget();
        let drives = self.drives.as_deref().unwrap_or_default();
        let mut found = (0..)
            .zip(drives)
            .filter(|(_, drive)| drive.existing.is_some());
        self.chosen = match (found.next(), found.next()) {
            (Some((index, _)), None) => Some(index),
            _ => None,
        };
    }

    /// Ciò che si sapeva riguardava un altro disco, o lo stesso prima di una correzione.
    fn forget(&mut self) {
        self.documents = None;
        self.message = None;
    }

    pub(crate) fn end_check(&mut self, result: Result<Documents, Trouble>) {
        match result {
            Ok(documents) => {
                self.documents = Some(documents);
                self.show(Screen::Checked, BACK);
            }
            Err(trouble) => {
                self.message = Some(explain(trouble));
                self.show(Screen::Health, CHECK);
            }
        }
    }

    /// Il disco scelto, com'è adesso.
    pub(crate) fn replace_drive(&mut self, drive: Drive) {
        let place = self.drives.as_mut().zip(self.chosen);
        if let Some(old) = place.and_then(|(drives, index)| drives.get_mut(index)) {
            *old = drive;
        }
    }

    pub(crate) fn end_fix(&mut self, result: Result<Fix, Trouble>, drive: Drive) {
        self.forget();
        self.message = Some(match result {
            Ok(fix) => done(fix),
            Err(trouble) => explain(trouble),
        });
        let is_known = drive.existing.is_some();
        self.replace_drive(drive);
        if is_known {
            // Ciò che di solito si fa dopo.
            let can_start = self
                .existing()
                .is_some_and(|existing| existing.active.is_some());
            let next = match result {
                Err(_) => BACK,
                Ok(Fix::Table) => CHECK,
                Ok(_) if can_start => RESTART,
                Ok(_) => Fix::System.id(),
            };
            self.show(Screen::Health, next);
        } else {
            self.chosen = None;
            self.show(Screen::Broken, BACK);
        }
    }

    pub(crate) fn activate_repair(&mut self, id: WidgetId) {
        match (self.screen, id) {
            (Screen::Broken, CONTINUE) if self.existing().is_some() => {
                self.forget();
                self.show(Screen::Health, BACK);
            }
            (Screen::Broken, BACK) => {
                self.forget();
                self.show(Screen::Welcome, CONTINUE);
            }
            (Screen::Broken, id) => {
                let drives = self.drives.as_deref().unwrap_or_default();
                let found = self.find_disk(id);
                if found.is_some_and(|index| drives[index].existing.is_some()) {
                    self.forget();
                    self.chosen = found;
                }
            }
            (Screen::Health, BACK) => self.show(Screen::Broken, CONTINUE),
            (Screen::Health, CHECK) if self.is_table_intact() && !self.is_locked() => {
                let Some(number) = self.drive().map(|drive| drive.number) else {
                    return;
                };
                self.forget();
                self.computer.check_documents(number);
                self.show(Screen::Checking, CONTINUE);
            }
            (Screen::Health, UNLOCK) if self.is_locked() => self.begin_unlock(),
            (Screen::Unlock, id) => self.activate_unlock(id),
            (Screen::Health | Screen::Checked, SAVE) => self.begin_save(),
            (Screen::Health, id) => {
                let fixes = [Fix::Table, Fix::Previous, Fix::System];
                let chosen = fixes.into_iter().find(|fix| fix.id() == id);
                if let Some(fix) = chosen.filter(|fix| self.can(*fix)) {
                    self.show(Screen::Confirm(fix), BACK);
                }
            }
            (Screen::Checked, CONFIRM) if self.can(Fix::Documents) => self.fix(Fix::Documents),
            (Screen::Checked | Screen::Confirm(_), BACK) => self.show(Screen::Health, BACK),
            (Screen::Confirm(fix), CONFIRM) if self.can(fix) => self.fix(fix),
            _ => {}
        }
    }

    fn fix(&mut self, fix: Fix) {
        let Some(number) = self.drive().map(|drive| drive.number) else {
            return;
        };
        self.computer.fix(number, fix);
        self.show(Screen::Fixing(fix, 0.0), CONTINUE);
    }

    fn is_locked(&self) -> bool {
        self.existing().is_some_and(|existing| existing.is_locked)
    }

    fn is_table_intact(&self) -> bool {
        self.existing()
            .is_some_and(|existing| !existing.is_table_damaged)
    }

    fn can(&self, fix: Fix) -> bool {
        match fix {
            Fix::Table => self.existing().is_some() && !self.is_table_intact(),
            // Le altre scrivono in posti che si trovano grazie alla tabella.
            _ if !self.is_table_intact() => false,
            Fix::Documents => self
                .documents
                .as_ref()
                .is_some_and(|documents| documents.problems > 0 && documents.losses.is_empty()),
            Fix::Previous => self
                .existing()
                .is_some_and(|existing| existing.previous.is_some()),
            Fix::System => true,
        }
    }

    pub(crate) fn broken(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let describe = |drive: &Drive| {
            let text = match (&drive.existing, drive.has_nova) {
                (Some(_), _) => "contiene NOVA OS",
                (None, true) => "contiene solo una parte di NOVA OS",
                (None, false) => "non contiene NOVA OS",
            };
            text.into()
        };
        let mut rows = vec![Node::paragraph("Che cosa riparare?", TextRole::Title)];
        rows.extend(self.message.map(body));
        rows.push(self.disk_list(|drive| drive.existing.is_some(), describe, theme));
        let next = button(CONTINUE, "Continua", ButtonStyle::Primary);
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [next.disabled(self.existing().is_none())],
        ));
        rows
    }

    pub(crate) fn health(&self) -> Vec<Node> {
        let (Some(existing), Some(index)) = (self.existing(), self.chosen) else {
            return Vec::new();
        };
        let title = format!("NOVA OS sul disco {}", index + 1);
        let mut rows = vec![Node::paragraph(title, TextRole::Title)];
        rows.extend(self.message.map(body));
        let start = match existing.active {
            Some(version) => format!("Si avvia la versione {}.", number(version)),
            None => "Il disco non dice più quale versione avviare: serve reinstallare.".into(),
        };
        let documents = if existing.is_locked {
            "I documenti sono cifrati: per copiarli o controllarli serve la frase."
        } else if existing.has_documents {
            "I documenti si aprono."
        } else if existing.is_encrypted {
            "La frase è giusta, ma i documenti sono danneggiati: controllali."
        } else {
            "I documenti non si aprono: controllali."
        };
        rows.push(body(format!("{start} {documents}")).secondary());

        let is_damaged = existing.is_table_damaged;
        let item = |id, icon, label: &str, detail: &str, is_enabled: bool| {
            let detail = match is_damaged && id != Fix::Table.id() {
                true => "Prima correggi la tabella delle partizioni",
                false => detail,
            };
            Node::list_item(id, icon, label, detail).disabled(!is_enabled)
        };
        // Si può fare con qualunque danno, e conviene farlo per primo.
        let detail = if existing.is_encrypted {
            "Su un disco USB, dove non saranno cifrati"
        } else {
            "Su un disco USB, senza cambiare questo"
        };
        let mut items = Vec::new();
        if existing.is_locked {
            let detail = "Con la frase, o con la chiave di recupero";
            let label = "Apri i documenti cifrati";
            items.push(Node::list_item(UNLOCK, "files", label, detail));
        }
        items.push(
            Node::list_item(SAVE, "files", "Copia i documenti", detail)
                .disabled(existing.is_locked),
        );
        if is_damaged {
            items.push(item(
                Fix::Table.id(),
                "disks",
                "Correggi la tabella delle partizioni",
                "È danneggiata, ma ne resta una copia",
                true,
            ));
        }
        let detail = "Legge soltanto";
        items.push(item(
            CHECK,
            "system-monitor",
            "Controlla i documenti",
            detail,
            !is_damaged && !existing.is_locked,
        ));
        if let Some(previous) = existing.previous {
            let label = format!("Torna alla versione {}", number(previous));
            let detail = "I documenti restano come sono";
            items.push(item(
                Fix::Previous.id(),
                "settings",
                &label,
                detail,
                self.can(Fix::Previous),
            ));
        }
        let label = format!("Reinstalla NOVA OS {}", number(existing.available));
        let detail = "Utenti, documenti e applicazioni restano";
        items.push(item(
            Fix::System.id(),
            "store",
            &label,
            detail,
            self.can(Fix::System),
        ));
        rows.push(Node::column(items).width(Length::Fill));
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [button(RESTART, "Riavvia", ButtonStyle::Secondary)],
        ));
        rows
    }

    pub(crate) fn checked(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let Some(documents) = &self.documents else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        let mut others = Vec::new();
        if documents.losses.is_empty() {
            let (title, text) = match documents.problems {
                0 => (
                    "I documenti sono a posto".into(),
                    "Il controllo non ha trovato problemi.",
                ),
                count => (
                    match count {
                        1 => "Un problema da correggere".into(),
                        count => format!("{count} problemi da correggere"),
                    },
                    "Si correggono senza perdere nulla. Il controllo non ha ancora scritto niente.",
                ),
            };
            rows.push(Node::paragraph(title, TextRole::Title));
            rows.push(body(text).secondary());
            if documents.problems > 0 {
                others.push(button(CONFIRM, "Correggi", ButtonStyle::Primary));
            }
        } else {
            let title = "Qualcosa non si può recuperare del tutto";
            rows.push(Node::paragraph(title, TextRole::Title));
            let lines = documents.losses.iter();
            let lines: Vec<_> = lines.map(|line| body(line.as_str())).collect();
            // Un percorso lungo occupa più righe.
            let is_long = lines.len() > MAX_LINES / 2;
            rows.push(self.list("Documenti danneggiati", lines, is_long, theme));
            rows.push(
                body(
                    "Da qui non elimino nulla e non ho cambiato il disco. Puoi copiare ciò che si legge su un disco USB. Per decidere file per file, collega il disco a un altro computer con NOVA OS e apri RustyDisks.",
                )
                .secondary(),
            );
            others.push(button(SAVE, "Copia i documenti", ButtonStyle::Primary));
        }
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            others,
        ));
        rows
    }

    pub(crate) fn confirm(&self, fix: Fix) -> Vec<Node> {
        let Some(existing) = self.existing() else {
            return Vec::new();
        };
        let (title, text, label) = match fix {
            Fix::Table => (
                "Correggi la tabella delle partizioni".into(),
                "La tabella dice dove comincia ogni parte del disco. Riscrivo la prima copia usando la seconda, che è integra. Il contenuto delle partizioni non cambia.".into(),
                "Correggi",
            ),
            Fix::Previous => {
                let version = number(existing.previous.unwrap_or_default());
                (
                    format!("Torna alla versione {version}"),
                    "Dal prossimo avvio si usa quella. La versione di adesso resta sul disco, e i documenti non cambiano.".into(),
                    "Torna indietro",
                )
            }
            Fix::System => {
                let kept = match existing.active {
                    Some(version) => format!(
                        "La versione {}, che si avvia adesso, resta sul disco. L'altra viene sostituita.",
                        number(version)
                    ),
                    None => "Il disco non dice più quali versioni contiene: una viene sostituita.".into(),
                };
                (
                    format!("Reinstalla NOVA OS {}", number(existing.available)),
                    format!("Il sistema viene copiato dal supporto. {kept} Utenti, documenti e applicazioni non cambiano."),
                    "Reinstalla",
                )
            }
            // Si conferma dall'esito del controllo.
            Fix::Documents => return Vec::new(),
        };
        vec![
            Node::paragraph(title, TextRole::Title),
            body(text),
            buttons(
                Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
                [button(CONFIRM, label, ButtonStyle::Primary)],
            ),
        ]
    }
}

pub(crate) fn checking() -> Vec<Node> {
    vec![
        Node::paragraph("Controllo dei documenti", TextRole::Title),
        body("Legge soltanto. Con un disco grande può richiedere alcuni minuti.").secondary(),
    ]
}

pub(crate) fn fixing(fix: Fix, share: f32) -> Vec<Node> {
    let mut rows = Vec::new();
    if fix == Fix::System {
        // Le parti che seguono la copia non si misurano.
        let percent = (share * 100.0).floor().min(99.0);
        rows.push(centered(Node::ring(share, RING_SIZE)));
        rows.push(centered(Node::text(
            format!("{percent}%"),
            TextRole::Heading,
        )));
    }
    rows.push(centered(Node::text(
        "Riparazione in corso",
        TextRole::Title,
    )));
    rows.push(body("Non spegnere il computer e non togliere il supporto.").secondary());
    rows
}
