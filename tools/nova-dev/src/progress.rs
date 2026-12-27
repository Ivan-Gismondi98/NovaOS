//! Statistica di avanzamento del README, calcolata dalle voci di `docs/avanzamento.md`.

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{Error, scenario};

const LIST: &str = "docs/avanzamento.md";
const README: &str = "README.md";
const START: &str = "<!-- avanzamento: inizio, scritto da `cargo nova progress` -->\n";
const END: &str = "<!-- avanzamento: fine -->";
/// Caselle della barra.
const CELLS: u32 = 10;

#[derive(Debug, PartialEq, Eq)]
struct Phase {
    number: String,
    name: String,
    weight: u32,
    state: String,
    todo: u32,
    virtual_only: u32,
    complete: u32,
}

impl Phase {
    fn items(&self) -> u32 {
        self.todo + self.virtual_only + self.complete
    }

    /// Mezze voci raggiunte: una voce provata solo in QEMU ne vale una, una completa due.
    fn halves(&self) -> u32 {
        self.virtual_only + 2 * self.complete
    }

    fn percent(&self) -> u32 {
        self.halves() * 100 / (2 * self.items())
    }
}

/// Riscrive la statistica nel README.
pub(crate) fn update() -> Result<(), Error> {
    let root = root();
    let path = root.join(README);
    let readme = fs::read_to_string(&path)?;
    let updated = refresh(&readme, &root)?;
    if updated == readme {
        println!("La statistica del README è già aggiornata");
    } else {
        fs::write(&path, updated)?;
        println!("Statistica del README aggiornata");
    }
    Ok(())
}

pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// README con la statistica ricalcolata.
fn refresh(readme: &str, root: &Path) -> Result<String, Error> {
    let phases = parse(&fs::read_to_string(root.join(LIST))?, root)?;
    let missing = || format!("{README}: mancano i delimitatori della statistica");
    let (before, rest) = readme.split_once(START).ok_or_else(missing)?;
    let (_, after) = rest.split_once(END).ok_or_else(missing)?;
    Ok(format!("{before}{START}{}{END}{after}", render(&phases)))
}

fn parse(text: &str, root: &Path) -> Result<Vec<Phase>, Error> {
    let mut phases: Vec<Phase> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let error = |reason: &str| format!("{LIST}, riga {}: {reason}", index + 1);
        if let Some(title) = line.strip_prefix("## Fase ") {
            let (number, name) = title
                .split_once(": ")
                .ok_or_else(|| error("manca il nome della fase"))?;
            phases.push(Phase {
                number: number.into(),
                name: name.into(),
                weight: 0,
                state: String::new(),
                todo: 0,
                virtual_only: 0,
                complete: 0,
            });
            continue;
        }
        // Prima della prima fase ci sono solo le regole.
        let Some(phase) = phases.last_mut() else {
            continue;
        };
        if let Some(rest) = line.strip_prefix("Peso ") {
            let (weight, state) = rest
                .strip_suffix('.')
                .and_then(|rest| rest.split_once(", "))
                .ok_or_else(|| error("il peso va scritto come \"Peso 2, conclusa.\""))?;
            phase.weight = weight
                .parse()
                .ok()
                .filter(|weight| *weight > 0)
                .ok_or_else(|| error("peso non valido"))?;
            if !["conclusa", "in corso", "non iniziata"].contains(&state) {
                return Err(error("stato della fase sconosciuto").into());
            }
            phase.state = state.into();
        } else if let Some(item) = line.strip_prefix("- ") {
            let (kind, description) = item
                .split_once(": ")
                .ok_or_else(|| error("manca la descrizione della voce"))?;
            if description.trim().is_empty() {
                return Err(error("manca la descrizione della voce").into());
            }
            let proof = |prefix: &str| {
                kind.strip_prefix(prefix)
                    .and_then(|kind| kind.strip_prefix(", `"))
                    .and_then(|kind| kind.strip_suffix('`'))
            };
            if kind == "da fare" {
                phase.todo += 1;
            } else if let Some(name) = proof("QEMU") {
                scenario::find(name).ok_or_else(|| error("scenario sconosciuto"))?;
                phase.virtual_only += 1;
            } else if let Some(document) = proof("completa") {
                if !root.join(document).is_file() {
                    return Err(error("il documento non esiste").into());
                }
                phase.complete += 1;
            } else {
                return Err(error("stato della voce sconosciuto").into());
            }
        } else if !line.is_empty() {
            return Err(error("riga non prevista").into());
        }
    }
    if phases.is_empty() {
        return Err(format!("{LIST}: nessuna fase").into());
    }
    for phase in &phases {
        if phase.weight == 0 || phase.items() == 0 {
            return Err(format!("{LIST}, fase {}: mancano peso o voci", phase.number).into());
        }
    }
    Ok(phases)
}

/// Media delle fasi secondo il peso, arrotondata per difetto.
fn total(phases: &[Phase]) -> u32 {
    let weights: u32 = phases.iter().map(|phase| phase.weight).sum();
    let reached: f64 = phases
        .iter()
        .map(|phase| f64::from(phase.weight * phase.halves()) / f64::from(2 * phase.items()))
        .sum();
    // Il margine evita che un totale esatto scenda di uno per l'arrotondamento.
    let percent = reached * 100.0 / f64::from(weights) + 1e-9;
    (0..=100)
        .rev()
        .find(|value| f64::from(*value) <= percent)
        .unwrap_or(0)
}

fn bar(percent: u32) -> String {
    let full = percent * CELLS / 100;
    (0..CELLS)
        .map(|cell| if cell < full { '█' } else { '░' })
        .collect()
}

fn render(phases: &[Phase]) -> String {
    let percent = total(phases);
    let sum = |count: fn(&Phase) -> u32| phases.iter().map(count).sum::<u32>();
    let mut text = format!(
        "**Totale: `{}` {percent}% fatto, {}% da fare.**\n\n\
         Su {} voci, {} sono complete, {} funzionano solo in QEMU e {} sono da fare.\n\n\
         | Fase | Contenuto | Avanzamento | Complete | Solo QEMU | Da fare | Peso | Stato |\n\
         |---|---|---|---:|---:|---:|---:|---|\n",
        bar(percent),
        100 - percent,
        sum(Phase::items),
        sum(|phase| phase.complete),
        sum(|phase| phase.virtual_only),
        sum(|phase| phase.todo),
    );
    for phase in phases {
        let percent = phase.percent();
        // Scrivere in una stringa non può fallire.
        let _ = writeln!(
            text,
            "| {} | {} | `{}` {percent}% | {} | {} | {} | {} | {} |",
            phase.number,
            phase.name,
            bar(percent),
            phase.complete,
            phase.virtual_only,
            phase.todo,
            phase.weight,
            phase.state,
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_text(text: &str) -> Result<Vec<Phase>, String> {
        parse(text, &root()).map_err(|error| error.to_string())
    }

    #[test]
    fn readme_matches_the_list() {
        let root = root();
        let readme = fs::read_to_string(root.join(README)).unwrap();
        assert!(
            refresh(&readme, &root).unwrap() == readme,
            "statistica del README non aggiornata: eseguire `cargo nova progress`"
        );
    }

    #[test]
    fn virtual_items_count_half_and_phases_count_by_weight() {
        let phases = parse_text(
            "Regole\n- ignorata\n\
             ## Fase 0: Prima\n\nPeso 1, conclusa.\n\n- completa, `README.md`: a\n\
             ## Fase 14B: Seconda\n\nPeso 3, in corso.\n\n- QEMU, `avvio`: b\n- da fare: c\n",
        )
        .unwrap();
        assert_eq!(phases[0].percent(), 100);
        assert_eq!(phases[1].percent(), 25);
        // (1 × 100 + 3 × 25) / 4 = 43,75
        assert_eq!(total(&phases), 43);
        let text = render(&phases);
        assert!(text.contains("`████░░░░░░` 43% fatto, 57% da fare."));
        assert!(text.contains("| 14B | Seconda | `██░░░░░░░░` 25% | 0 | 1 | 1 | 3 | in corso |"));
    }

    #[test]
    fn exact_totals_are_not_rounded_down() {
        for (items, expected) in [
            ("- completa, `README.md`: a\n", 100),
            ("- QEMU, `avvio`: a\n", 50),
            ("- da fare: a\n", 0),
        ] {
            let text = ["0", "1", "2"]
                .map(|number| format!("## Fase {number}: Nome\nPeso 7, in corso.\n{items}"))
                .concat();
            assert_eq!(total(&parse_text(&text).unwrap()), expected);
        }
    }

    #[test]
    fn rejects_wrong_lines() {
        for (item, reason) in [
            ("- QEMU, `inesistente`: a", "scenario sconosciuto"),
            ("- QEMU: a", "stato della voce sconosciuto"),
            (
                "- completa, `docs/inesistente.md`: a",
                "il documento non esiste",
            ),
            ("- quasi: a", "stato della voce sconosciuto"),
            ("- da fare", "manca la descrizione"),
            ("testo", "riga non prevista"),
            ("Peso 0, conclusa.", "peso non valido"),
            ("Peso 2, finita.", "stato della fase sconosciuto"),
        ] {
            let text = format!("## Fase 0: Nome\nPeso 1, conclusa.\n- da fare: a\n{item}\n");
            let error = parse_text(&text).unwrap_err();
            assert!(error.contains("riga 4"), "{error}");
            assert!(error.contains(reason), "{error}");
        }
        assert!(parse_text("## Fase 0: Nome\nPeso 1, conclusa.\n").is_err());
        assert!(parse_text("## Fase 0: Nome\n- da fare: a\n").is_err());
        assert!(parse_text("").is_err());
    }
}
