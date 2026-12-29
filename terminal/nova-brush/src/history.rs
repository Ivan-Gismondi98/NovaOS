//! Righe scritte dall'utente, conservate tra una finestra e l'altra.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Oltre, si riscrive il file con le sole righe più recenti.
const MAX_LENGTH: usize = 1 << 20;

/// Una riga della cronologia può contenere più righe.
fn encode(line: &str) -> String {
    line.replace('\\', "\\\\").replace('\n', "\\n")
}

fn decode(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => match characters.next() {
                Some('n') => text.push('\n'),
                Some(other) => text.push(other),
                None => {}
            },
            _ => text.push(character),
        }
    }
    text
}

/// Dalla riga più vecchia. Un file assente o rovinato non impedisce di usare la shell.
pub(crate) fn read(path: &Path) -> Vec<String> {
    let content = fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&content);
    let mut lines: Vec<_> = text.lines().map(decode).collect();
    let extra = lines.len().saturating_sub(nova_line_editor::HISTORY);
    lines.drain(..extra);
    if content.len() > MAX_LENGTH {
        let kept: String = lines.iter().map(|line| encode(line) + "\n").collect();
        let _ = fs::write(path, kept);
    }
    lines
}

/// Aggiunge una riga, che da ora è sul disco.
pub(crate) fn save(path: &Path, line: &str) -> io::Result<()> {
    let mut file = OpenOptions::new().append(true).create(true).open(path)?;
    file.write_all((encode(line) + "\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_back_as_they_were() {
        let path = std::env::temp_dir().join(format!("nova-cronologia-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        assert!(read(&path).is_empty());
        let lines = [
            r"echo a
b \ c",
            "for x in 1 2; do\n  echo $x\ndone",
            "è l'ultima",
        ];
        let lines = lines.map(|line| line.replace("\\n ", "\n "));
        for line in &lines {
            save(&path, line).unwrap();
        }
        assert_eq!(read(&path), lines);
        let count = nova_line_editor::HISTORY + 5;
        let long: String = (0..count)
            .map(|index| format!("{index} {}\n", "a".repeat(2000)))
            .collect();
        fs::write(&path, long).unwrap();
        assert_eq!(read(&path).len(), nova_line_editor::HISTORY);
        // Da ora il file contiene solo quelle.
        let kept = fs::read_to_string(&path).unwrap();
        assert!(kept.starts_with("5 a") && kept.lines().count() == nova_line_editor::HISTORY);
        fs::remove_file(&path).unwrap();
    }
}
