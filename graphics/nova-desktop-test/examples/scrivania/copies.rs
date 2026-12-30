//! Un disco per le copie di sicurezza, come nello scenario `impostazioni-copie`. Chiave, date e quantità sono inventate,
//! e la prova non le confronta.

use nova_backup_control::{Activity, Content, Disk, Outcome, Request, Saved, State};
use nova_ui::core::{Rect, Role, SemanticNode};
use rusty_settings::BackupContents;

/// Byte della partizione creata da `tools/nova-dev`, `backups.rs`.
const SIZE: u64 = 140 << 30;
const KEY: &str = "WWWW-WWWW-WWWW-WWWW-WWWW-WWWW-WWWW-WWWW-WWWW";
/// Documenti di ogni utente, vedere `files.rs`.
const DOCUMENTS: u32 = 6;

/// Il programma delle copie, che finisce subito ogni operazione.
#[derive(Default)]
pub(crate) struct Copies {
    pub(crate) state: State,
    pub(crate) contents: BackupContents,
}

impl Copies {
    /// Collega un disco che contiene le copie di un altro utente, oppure nessuna.
    pub(crate) fn plug(&mut self, is_used: bool) {
        self.contents.disks = vec![Disk {
            id: [1; 16],
            name: String::new(),
            bytes: SIZE,
            content: if is_used {
                Content::Other
            } else {
                Content::Nothing
            },
        }];
    }

    fn copy(&mut self, now: u64) {
        let copy = Saved {
            id: [self.contents.copies.len() as u8; 12],
            time: now,
            files: 10,
            bytes: 100_000,
            skipped: 0,
        };
        self.contents.copies.insert(0, copy);
        self.state.outcome = Some(Outcome::Copied { skipped: 0 });
    }

    /// `now` è in secondi dal 1970.
    pub(crate) fn change(&mut self, request: &Request<'_>, now: u64) -> bool {
        match request {
            Request::Create(_) => {
                self.state.has_archive = true;
                self.state.has_recovery_key = true;
                self.contents.recovery_key = Some(KEY.into());
                for disk in &mut self.contents.disks {
                    disk.content = Content::Own;
                }
                // La prima copia comincia da sola.
                self.copy(now);
            }
            Request::BackUp => self.copy(now),
            Request::Restore(..) => {
                self.state.outcome = Some(Outcome::Restored {
                    files: DOCUMENTS,
                    damaged: 0,
                });
            }
            Request::Browse(_) => self.state.outcome = Some(Outcome::Listed),
            Request::RestoreItem(..) => {
                self.state.outcome = Some(Outcome::Restored {
                    files: 1,
                    damaged: 0,
                });
            }
            Request::ForgetRecoveryKey => {
                self.state.has_recovery_key = false;
                self.contents.recovery_key = None;
            }
            // La prova scrive una chiave impossibile.
            _ => return false,
        }
        self.state.activity = Activity::Idle;
        self.state.revision += 1;
        true
    }
}

/// Parte delle impostazioni che cambia ogni volta: la chiave delle copie, le date, le quantità e l'indirizzo casuale
/// scelto per una rete Wi-Fi.
pub(crate) fn measured(node: &SemanticNode) -> Option<Rect> {
    let Rect {
        x,
        y,
        width,
        height,
    } = node.bounds;
    let is_measured = matches!(node.role, Role::Text | Role::Heading)
        && (KEY.starts_with(&node.name)
            || node.name.contains(" 2026, ")
            || node.name.contains(" file, ")
            || node.name == crate::services::OWN_ADDRESS_TEXT);
    // Un altro testo può essere un po' più largo, da una parte o dall'altra.
    let more = width * 0.3;
    is_measured.then(|| Rect::new(x - more, y, width + 2.0 * more, height))
}
