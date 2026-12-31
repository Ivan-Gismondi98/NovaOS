//! Protezioni e registro di RustySecurity. Le operazioni passate sono quelle che `tools/nova-dev` scrive sul disco, le
//! ultime quelle che il sistema registra durante la prova.

use nova_audit_log::{MAX_LINES, Record};
use nova_update_protocol::Versions;
use rusty_security::{Computer, Entry, Facts, Firewall, Refusal, Viewer};

use crate::services::MARIO;

const PAST: &str = include_str!("registro.txt");
/// Ciò che succede prima che la finestra si apra: il programma della prova crea gli utenti a ogni avvio.
const STARTED: [(&str, &str, &str); 6] = [
    ("NOVA", "sistema-avviato", "sistema"),
    ("identita", "account-creato", "mario"),
    ("NOVA", "sessione-avviata", "mario"),
    ("identita", "amministrazione", "mario"),
    ("identita", "account-creato", "anna"),
    ("identita", "account-creato", "luca"),
];

pub(crate) struct Protections {
    viewer: Viewer,
    /// Dalla più vecchia.
    lines: Vec<String>,
    /// Quante restano da leggere.
    left: usize,
    answer: Option<Result<(), Refusal>>,
    /// Il disco ha due versioni, e il firmware avvia solo ciò che è firmato.
    is_protected: bool,
}

impl Protections {
    pub(crate) fn new(user: &str, is_protected: bool) -> Self {
        let mut protections = Self {
            viewer: if user == "mario" {
                Viewer::Administrator
            } else {
                Viewer::Other
            },
            lines: PAST.lines().map(Into::into).collect(),
            left: 0,
            answer: None,
            is_protected,
        };
        for (origin, action, subject) in STARTED {
            protections.add(origin, action, subject, "riuscita");
        }
        protections
    }

    fn add(&mut self, origin: &str, action: &str, subject: &str, result: &str) {
        let number = self.lines.len() + 1;
        // L'ora vera è di qualche minuto dopo: la prova non la confronta.
        let line = format!("{number} 2026-12-26T09:30:00Z {origin} {action} {subject} {result}");
        self.lines.push(line);
    }
}

impl Computer for Protections {
    fn facts(&mut self) -> Facts {
        Facts {
            firewall: Some(Firewall {
                rules: 0,
                is_private: None,
            }),
            // Altrove il disco non contiene due versioni, e Limine parte senza il programma di scelta, che è l'unico a
            // leggere le variabili del firmware.
            versions: self.is_protected.then_some(Versions {
                active: [1, 0, 0],
                ready: None,
                failed: None,
            }),
            secure_boot: self.is_protected.then_some(true),
            is_encrypted: Some(false),
        }
    }

    fn viewer(&mut self) -> Option<Viewer> {
        Some(self.viewer)
    }

    fn unlock(&mut self, password: &str) {
        let is_right = password == MARIO;
        let result = if is_right { "riuscita" } else { "fallita" };
        self.add("identita", "amministrazione", "mario", result);
        if is_right {
            self.add("identita", "registro-letto", "mario", "riuscita");
        }
        self.answer = Some(if is_right {
            Ok(())
        } else {
            Err(Refusal::Wrong)
        });
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        self.answer.take()
    }

    fn read(&mut self, is_restart: bool) -> Option<Vec<Entry>> {
        if is_restart {
            self.left = self.lines.len();
        }
        // Come il servizio: quante righe intere stanno in un messaggio.
        let mut room = MAX_LINES;
        let first = self.lines[..self.left].iter().rposition(|line| {
            let rest = room.checked_sub(line.len() + 1);
            room = rest.unwrap_or_default();
            rest.is_none()
        });
        let first = first.map_or(0, |last| last + 1);
        let lines = self.lines[first..self.left].iter().rev();
        self.left = first;
        let records = lines.map(|line| Record::parse(line.as_bytes()));
        records
            .map(|record| {
                let record = record?;
                Some(Entry {
                    number: record.number,
                    date: record.date.map(|date| date.as_secs()),
                    origin: record.origin.into(),
                    action: record.action.into(),
                    subject: record.subject.into(),
                    result: record.result,
                })
            })
            .collect()
    }
}
