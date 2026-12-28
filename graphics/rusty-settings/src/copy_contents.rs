//! I documenti di una copia, nella pagina "Copie di sicurezza": si sfogliano e se ne ripristina uno solo.

use nova_backup_control::{Activity, CopyId, Item, ItemKind, Outcome, Request, Saved, State};
use nova_ui::core::{ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::base;

use crate::Settings;
use crate::backups::{count, show_progress};
use crate::pages::{caption, group, heading};

const OPEN: WidgetId = WidgetId::new("sfoglia-copia");
const ITEM: WidgetId = WidgetId::new("voce-della-copia");
const UP: WidgetId = WidgetId::new("cartella-superiore");
const RESTORE: WidgetId = WidgetId::new("ripristina-voce");
const CLOSE: WidgetId = WidgetId::new("chiudi-copia");
const MORE: WidgetId = WidgetId::new("altre-voci");

/// Voci mostrate prima che l'utente chieda le altre.
const FEW: usize = 100;

#[derive(Debug)]
pub(crate) struct Contents {
    copy: Saved,
    /// Percorso dai documenti, vuoto per i documenti stessi.
    folder: String,
    /// Assenti finché il servizio non ha letto la copia.
    items: Option<Vec<Item>>,
    /// Nome del file scelto.
    chosen: Option<String>,
    shown: usize,
}

/// Pulsante che apre una copia, dalla più recente.
pub(crate) fn open_button(index: u32) -> Node {
    Node::button(OPEN.item(index), "Sfoglia", ButtonStyle::Secondary)
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

impl Settings {
    /// Aggiorna ciò che si sfoglia dopo un cambiamento del servizio.
    pub(crate) fn follow_contents(&mut self, state: Option<State>) {
        let Some(contents) = &self.backups.browsed else {
            return;
        };
        let copy = contents.copy.id;
        let copies = &self.backups.contents.copies;
        let is_known = copies.iter().any(|known| known.id == copy);
        let Some(state) = state.filter(|_| is_known) else {
            self.backups.browsed = None;
            return;
        };
        if contents.items.is_none() && state.activity == Activity::Idle {
            if state.outcome == Some(Outcome::Listed) {
                self.enter(String::new());
            } else {
                // La pagina dice perché non è riuscito.
                self.backups.browsed = None;
            }
        }
    }

    fn enter(&mut self, folder: String) {
        let Some(contents) = &mut self.backups.browsed else {
            return;
        };
        let items = self.services.backup_items(contents.copy.id, &folder);
        if items.is_none() {
            self.backups.browsed = None;
            self.problem = Some("La copia non si può più leggere. Aprila di nuovo.".into());
            return;
        }
        contents.items = items;
        contents.folder = folder;
        contents.chosen = None;
        contents.shown = FEW;
        self.scroll = 0.0;
    }

    /// `None` se si vede la pagina con tutte le copie.
    pub(crate) fn show_contents(&self, state: &State) -> Option<Node> {
        let contents = self.backups.browsed.as_ref()?;
        let items = contents.items.as_ref()?;
        let is_busy = state.activity != Activity::Idle;
        let place = contents.folder.split('/').filter(|name| !name.is_empty());
        let place = ["Documenti"].into_iter().chain(place);
        let mut nodes = vec![
            heading(&format!(
                "Copia di {}",
                self.written_time(contents.copy.time)
            )),
            Node::row([Node::paragraph(
                place.collect::<Vec<_>>().join(", "),
                TextRole::Body,
            )]),
        ];
        if state.outcome != Some(Outcome::Listed) {
            nodes.extend(show_progress(state));
        }
        let restore = match &contents.chosen {
            Some(name) => format!("Ripristina {name}"),
            None if contents.folder.is_empty() => "Ripristina tutto".into(),
            None => "Ripristina questa cartella".into(),
        };
        nodes.push(caption(
            "Ciò che ripristini arriva in una cartella nuova: i documenti di adesso non cambiano.",
        ));
        nodes.push(Node::row([Node::button(
            RESTORE,
            restore,
            ButtonStyle::Primary,
        )
        .disabled(is_busy)]));
        let up = (!contents.folder.is_empty())
            .then(|| Node::button(UP, "Cartella superiore", ButtonStyle::Secondary));
        let close = Node::button(CLOSE, "Tutte le copie", ButtonStyle::Secondary);
        let last = Node::spacer().height(Length::Content);
        let buttons: Vec<Node> = up.into_iter().chain([close, last]).collect();
        nodes.push(Node::row(buttons).gap(base::SPACE_2));
        nodes.extend(
            (0..)
                .zip(items.iter().take(contents.shown))
                .map(|(index, item)| {
                    let (icon, detail) = match item.kind {
                        ItemKind::Folder => ("folder", "Cartella".into()),
                        ItemKind::File { bytes } => ("file", size(bytes)),
                    };
                    Node::list_item(ITEM.item(index), icon, item.name.as_str(), detail)
                        .selected(contents.chosen.as_ref() == Some(&item.name))
                }),
        );
        if items.is_empty() {
            nodes.push(caption("La cartella è vuota."));
        }
        if let Some(more) = items
            .len()
            .checked_sub(contents.shown)
            .filter(|more| *more > 0)
        {
            let label = format!("Mostra {}", count(more as u64, "altra voce", "altre voci"));
            nodes.push(Node::row([Node::button(
                MORE,
                label,
                ButtonStyle::Secondary,
            )]));
        }
        Some(group(nodes))
    }

    /// Falso se l'azione non riguarda ciò che si sfoglia.
    pub(crate) fn act_on_contents(&mut self, id: WidgetId) -> bool {
        let mut copies = (0..).zip(&self.backups.contents.copies);
        if let Some((_, copy)) = copies.find(|(index, _)| id == OPEN.item(*index)) {
            let copy = *copy;
            self.backups.browsed = Some(Contents {
                copy,
                folder: String::new(),
                items: None,
                chosen: None,
                shown: FEW,
            });
            if !self.perform_backup(&Request::Browse(copy.id)) {
                self.backups.browsed = None;
            }
            return true;
        }
        let Some(contents) = &mut self.backups.browsed else {
            return false;
        };
        match id {
            CLOSE => {
                self.backups.browsed = None;
                self.scroll = 0.0;
            }
            UP => {
                let folder = contents.folder.rsplit_once('/');
                let folder = folder.map_or("", |(folder, _)| folder).to_owned();
                self.enter(folder);
            }
            MORE => contents.shown += FEW,
            RESTORE => {
                let path = match &contents.chosen {
                    Some(name) => join(&contents.folder, name),
                    None => contents.folder.clone(),
                };
                let copy = contents.copy;
                self.restore_from(copy.id, copy.time, &path);
            }
            _ => {
                let items = contents.items.iter().flatten();
                let mut items = (0..).zip(items);
                let Some((_, item)) = items.find(|(index, _)| id == ITEM.item(*index)) else {
                    return false;
                };
                if item.kind == ItemKind::Folder {
                    let folder = join(&contents.folder, &item.name);
                    self.enter(folder);
                } else {
                    contents.chosen = Some(item.name.clone());
                }
            }
        }
        true
    }

    /// Senza un percorso ripristina tutti i documenti.
    pub(crate) fn restore_from(&mut self, copy: CopyId, time: u64, path: &str) {
        let folder = self.folder_name(time);
        self.perform_backup(&if path.is_empty() {
            Request::Restore(copy, &folder)
        } else {
            Request::RestoreItem(copy, &folder, path)
        });
    }
}
