//! Protezioni e registro delle operazioni.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{About, Advice, Weight};

/// Quanto si guarda indietro nel registro.
const RECENT: u64 = 7 * 24 * 60 * 60;
const HOUR: u64 = 60 * 60;
/// Password sbagliate in un'ora: una o due capitano a tutti.
const WRONG_PASSWORDS: usize = 5;
/// Interruzioni dello stesso servizio in un giorno.
const INTERRUPTIONS: usize = 3;

/// Ciò che dicono i servizi. Una versione assente non dà consigli.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protections {
    /// Il servizio che gestisce il firewall risponde.
    pub has_firewall: bool,
    /// Versione del sistema che si userà dal prossimo avvio.
    pub ready: Option<[u32; 3]>,
    /// Versione che non è riuscita ad avviarsi.
    pub failed: Option<[u32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
    Denied,
}

/// Una riga del registro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operation<'a> {
    /// Secondi dal 1970. Senza data non si sa se è recente, e non conta.
    pub date: Option<u64>,
    pub action: &'a str,
    pub subject: &'a str,
    pub outcome: Outcome,
}

impl Operation<'_> {
    fn is_wrong_password(&self) -> bool {
        self.outcome == Outcome::Failure
            && matches!(self.action, "accesso" | "sblocco" | "amministrazione")
    }

    fn is_damaged_file(&self) -> bool {
        self.action.ends_with("-alterato")
            || self.action.ends_with("-alterati")
            || self.action.ends_with("-alterate")
            || self.action == "segreti-illeggibili"
    }
}

/// Quante operazioni dello stesso soggetto stanno in un periodo, e la data dell'ultima.
struct Repeated<'a> {
    subject: &'a str,
    count: usize,
    date: u64,
}

/// I soggetti con almeno `least` operazioni in un periodo di `span` secondi, dal gruppo più recente.
fn repeated<'a>(
    operations: impl Iterator<Item = (u64, &'a str)>,
    span: u64,
    least: usize,
) -> Vec<Repeated<'a>> {
    let mut operations: Vec<_> = operations.collect();
    // Dalla più recente: una data corretta dal server dell'ora può mettere in disordine il registro.
    operations.sort_by(|first, second| second.cmp(first));
    let mut groups: Vec<Repeated<'a>> = Vec::new();
    for (index, (date, subject)) in operations.iter().enumerate() {
        if groups.iter().any(|group| group.subject == *subject) {
            continue;
        }
        let same = operations[index..].iter();
        let count = same
            .take_while(|(other, _)| date - other <= span)
            .filter(|(_, other)| other == subject)
            .count();
        if count >= least {
            groups.push(Repeated {
                subject,
                count,
                date: *date,
            });
        }
    }
    groups
}

/// Consigli su protezioni e registro, dal più importante. L'ordine delle operazioni non conta. Senza il registro
/// l'elenco è vuoto e restano quelli sulle protezioni.
#[must_use]
pub fn security(protections: &Protections, operations: &[Operation<'_>]) -> Vec<Advice> {
    let mut list = system(protections);
    // «Adesso» è l'ultima operazione: aprire il registro ne aggiunge una.
    let now = operations
        .iter()
        .filter_map(|operation| operation.date)
        .max();
    let recent = |accepts: fn(&Operation<'_>) -> bool| {
        operations.iter().filter_map(move |operation| {
            let date = operation.date?;
            let is_recent = now? - date <= RECENT;
            (is_recent && accepts(operation)).then_some((date, operation.subject))
        })
    };
    let advice = |rule, weight, title: String, text: &str, reason: String, date| Advice {
        rule,
        weight,
        about: About::Log,
        title,
        text: text.into(),
        reason,
        date: Some(date),
    };
    let wrong = repeated(
        recent(|operation| operation.is_wrong_password()),
        HOUR,
        WRONG_PASSWORDS,
    );
    list.extend(wrong.into_iter().map(|group| {
        advice(
            "password-sbagliate",
            Weight::Now,
            format!("Molte password sbagliate per «{}»", group.subject),
            "Se chi usa questo nome non le ha scritte, qualcuno ha provato a entrare: conviene cambiare la password e bloccare lo schermo quando ci si allontana.",
            format!("{} password sbagliate in meno di un'ora.", group.count),
            group.date,
        )
    }));
    let foreign = recent(|operation| operation.action == "firma-diversa");
    if let Some((date, _)) = foreign.max() {
        list.push(advice(
            "firma-diversa",
            Weight::Now,
            "Rifiutata una versione del sistema con la firma sbagliata".into(),
            "Il computer non l'ha installata. Controlla da dove veniva il file, e usa soltanto gli aggiornamenti di NOVA OS.",
            "La firma non era quella di chi prepara NOVA OS.".into(),
            date,
        ));
    }
    let foreign = recent(|operation| operation.action == "editore-diverso");
    list.extend(repeated(foreign, HOUR, 1).into_iter().map(|group| {
        advice(
            "editore-diverso",
            Weight::Useful,
            format!("«{}» arrivava da un altro editore", group.subject),
            "Non è stata installata al posto di quella che avevi. Se vuoi cambiare editore, prima rimuovi l'applicazione e controlla di chi è quella nuova.",
            "La firma non era quella dell'editore da cui l'avevi avuta.".into(),
            group.date,
        )
    }));
    let stopped = recent(|operation| operation.action == "servizio-finito");
    let stopped = repeated(stopped, 24 * HOUR, INTERRUPTIONS);
    list.extend(stopped.into_iter().map(|group| {
        advice(
            "servizio-interrotto",
            Weight::Useful,
            format!("Il servizio «{}» si interrompe spesso", group.subject),
            "Riparte da solo, ma ciò che dipende da lui può non rispondere. Riavvia il computer; se succede ancora installa l'ultima versione di NOVA OS.",
            format!("Si è interrotto {} volte in un giorno.", group.count),
            group.date,
        )
    }));
    let damaged: Vec<_> = recent(|operation| operation.is_damaged_file()).collect();
    if let Some((date, _)) = damaged.iter().max() {
        list.push(advice(
            "file-rovinati",
            Weight::Useful,
            "Alcuni file del sistema erano rovinati".into(),
            "Può succedere se la corrente manca mentre il computer lavora, oppure se il disco si sta guastando. Tieni una copia dei documenti su un altro disco e controlla questo.",
            match damaged.len() {
                1 => "Un file rovinato negli ultimi sette giorni.".into(),
                count => format!("{count} file rovinati negli ultimi sette giorni."),
            },
            *date,
        ));
    }
    list.sort_by_key(|advice| advice.weight);
    list
}

fn system(protections: &Protections) -> Vec<Advice> {
    let advice = |rule, weight, title: &str, text: &str, reason| Advice {
        rule,
        weight,
        about: About::Computer,
        title: title.into(),
        text: text.into(),
        reason,
        date: None,
    };
    let version = |[major, minor, patch]: [u32; 3]| format!("{major}.{minor}.{patch}");
    let mut list = Vec::new();
    if !protections.has_firewall {
        list.push(advice(
            "firewall-assente",
            Weight::Now,
            "Il firewall non risponde",
            "Salva il lavoro e riavvia il computer. Fino ad allora non usare reti che non conosci.",
            "Il servizio che lo gestisce non ha risposto.".into(),
        ));
    }
    if let Some(ready) = protections.ready {
        list.push(advice(
            "versione-pronta",
            Weight::Useful,
            "Riavvia per usare la nuova versione",
            "È già installata, e il computer la userà dal prossimo avvio. Se non funziona torna da solo a quella di adesso.",
            format!("È pronta la versione {}.", version(ready)),
        ));
    }
    if let Some(failed) = protections.failed {
        list.push(advice(
            "versione-non-riuscita",
            Weight::Known,
            "L'ultima versione non è riuscita ad avviarsi",
            "Il computer è tornato a quella di prima. Non serve fare nulla: la prossima versione prenderà il suo posto.",
            format!("Non è riuscita la versione {}.", version(failed)),
        ));
    }
    list
}

#[cfg(test)]
mod tests {
    use std::vec;

    use super::*;

    const DAY: u64 = 24 * HOUR;
    const START: u64 = 1_798_000_000;
    const FINE: Protections = Protections {
        has_firewall: true,
        ready: None,
        failed: None,
    };

    fn operation(date: u64, action: &'static str, subject: &'static str) -> Operation<'static> {
        Operation {
            date: Some(START + date),
            action,
            subject,
            outcome: Outcome::Failure,
        }
    }

    fn rules(operations: &[Operation<'_>]) -> Vec<&'static str> {
        let list = security(&FINE, operations);
        list.iter().map(|advice| advice.rule).collect()
    }

    #[test]
    fn a_healthy_computer_needs_nothing() {
        assert!(security(&FINE, &[]).is_empty());
        let mut operations = vec![
            operation(0, "accesso", "anna"),
            operation(100, "servizio-finito", "voce"),
            operation(200, "accesso", "mario"),
        ];
        // Riuscite, non contano.
        operations.extend((0..20).map(|time| Operation {
            outcome: Outcome::Success,
            ..operation(300 + time, "sblocco", "mario")
        }));
        assert_eq!(rules(&operations), [""; 0]);
    }

    #[test]
    fn what_the_system_says_comes_first_by_weight() {
        let protections = Protections {
            has_firewall: false,
            ready: Some([1, 2, 0]),
            failed: Some([1, 1, 9]),
        };
        let list = security(&protections, &[]);
        let rules: Vec<_> = list.iter().map(|advice| advice.rule).collect();
        assert_eq!(
            rules,
            [
                "firewall-assente",
                "versione-pronta",
                "versione-non-riuscita"
            ]
        );
        assert_eq!(list[1].reason, "È pronta la versione 1.2.0.");
    }

    #[test]
    fn many_wrong_passwords_in_an_hour() {
        let tries = |step: u64| -> Vec<_> {
            (0..6)
                .map(|index| operation(index * step, "accesso", "anna"))
                .collect()
        };
        let list = security(&FINE, &tries(60));
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].rule, list[0].weight),
            ("password-sbagliate", Weight::Now)
        );
        assert!(list[0].title.contains("«anna»") && list[0].reason.starts_with("6 password"));
        assert_eq!(list[0].date, Some(START + 300));
        // Sparse nel tempo sono dimenticanze.
        assert_eq!(rules(&tries(HOUR)), [""; 0]);
        // E non si sommano tra utenti diversi.
        let mut both = tries(60);
        for operation in &mut both[..3] {
            operation.subject = "mario";
        }
        assert_eq!(rules(&both), [""; 0]);
        // L'ordine non conta.
        let mut reversed = tries(60);
        reversed.reverse();
        assert_eq!(rules(&reversed), ["password-sbagliate"]);
    }

    #[test]
    fn old_or_undated_operations_do_not_count() {
        let mut operations: Vec<_> = (0..6)
            .map(|index| operation(index, "accesso", "anna"))
            .collect();
        operations.push(operation(8 * DAY, "sistema-avviato", "sistema"));
        assert_eq!(rules(&operations), [""; 0]);
        operations.pop();
        for operation in &mut operations {
            operation.date = None;
        }
        assert_eq!(rules(&operations), [""; 0]);
    }

    #[test]
    fn services_files_and_signatures() {
        let operations = [
            operation(0, "servizio-finito", "voce"),
            operation(100, "servizio-finito", "voce"),
            operation(200, "servizio-finito", "voce"),
            operation(300, "servizio-finito", "suono"),
            operation(400, "preferenze-alterate", "mario"),
            operation(500, "firewall-alterato", "sistema"),
            operation(600, "editore-diverso", "editor"),
            operation(700, "firma-diversa", "sistema"),
        ];
        let list = security(&FINE, &operations);
        let rules: Vec<_> = list.iter().map(|advice| advice.rule).collect();
        assert_eq!(
            rules,
            [
                "firma-diversa",
                "editore-diverso",
                "servizio-interrotto",
                "file-rovinati"
            ]
        );
        assert!(list[2].title.contains("«voce»"));
        assert!(list[3].reason.starts_with("2 file"));
        assert!(list.iter().all(|advice| advice.about == About::Log));
    }
}
