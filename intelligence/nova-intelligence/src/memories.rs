//! Le domande ricordate, da conservare: due righe ciascuna.

use nova_intelligence_protocol::{MAX_MEMORIES, Memory};

/// Le righe che mancano o in più si ignorano.
#[must_use]
pub fn parse(text: &str) -> Vec<Memory> {
    let lines: Vec<_> = text.lines().map(join).collect();
    let (pairs, _) = lines.as_chunks();
    pairs
        .iter()
        .take(MAX_MEMORIES)
        .map(|[question, answer]| Memory::new(question, answer))
        .collect()
}

#[must_use]
pub fn text(memories: &[Memory]) -> String {
    let lines = memories
        .iter()
        .flat_map(|memory| [&memory.question, &memory.answer]);
    lines.map(|line| split(line) + "\n").collect()
}

/// Un testo su una riga sola.
fn split(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "")
}

fn join(line: &str) -> String {
    let mut text = String::new();
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('n') => text.push('\n'),
                other => text.extend(other),
            },
            other => text.push(other),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memories_survive_the_disk() {
        let memories = vec![
            Memory::new("Che cos'è \\n?", "Una riga.\nE un'altra."),
            Memory::new("E poi?", "Fine."),
        ];
        assert_eq!(parse(&text(&memories)), memories);
        assert!(parse("").is_empty());
        assert_eq!(parse("Sola?\n"), []);
    }
}
