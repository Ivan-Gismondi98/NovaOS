//! Riga incompleta e parole da completare con Tab.

use std::path::Path;

use brush_core::Shell;
use brush_core::completion::Completions;
use brush_core::parser::ParseError;
use nova_line_editor::Editor;

use crate::Extensions;

/// La riga va avanti nella prossima, per esempio dentro a un ciclo o a un testo tra virgolette.
pub(crate) fn is_incomplete(shell: &Shell<Extensions>, line: &str) -> bool {
    match shell.parse_string(line) {
        Err(ParseError::ParsingAtEndOfInput) => true,
        Err(ParseError::Tokenizing { inner, .. }) => inner.is_incomplete(),
        _ => false,
    }
}

/// Completa la parola al cursore. Se ci sono più possibilità scrive la parte comune e le restituisce.
pub(crate) async fn complete(
    shell: &mut Shell<Extensions>,
    editor: &mut Editor,
) -> Result<Vec<String>, brush_core::Error> {
    let (line, cursor) = editor.line();
    let Completions {
        insertion_index,
        candidates,
        options,
        ..
    } = shell.complete(&line, cursor).await?;
    let Some(common) = common(&candidates) else {
        return Ok(Vec::new());
    };
    let is_only = candidates.len() == 1;
    let is_name = options.treat_as_filenames && !options.no_autoquote_filenames;
    let mut text = if is_name {
        escape(common)
    } else {
        common.to_owned()
    };
    if is_only && options.treat_as_filenames && is_folder(shell, common) {
        text.push('/');
    } else if is_only && !options.no_trailing_space_at_end_of_line {
        text.push(' ');
    }
    let has_changed = line.get(insertion_index..cursor) != Some(text.as_str());
    if has_changed && !text.is_empty() {
        editor.replace(insertion_index, &text);
    }
    Ok(if is_only { Vec::new() } else { candidates })
}

/// Un nome come va scritto in una riga, dove spazi e simboli separano o comandano.
fn escape(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    for character in name.chars() {
        if " \t\"'\\$`&|;<>()*?[]{}#!".contains(character) {
            text.push('\\');
        }
        text.push(character);
    }
    text
}

/// Una cartella si completa con `/`, per continuare con ciò che contiene.
fn is_folder(shell: &Shell<Extensions>, name: &str) -> bool {
    let mut path = name.to_owned();
    if let (Some(rest), Some(home)) = (path.strip_prefix("~/"), shell.env_str("HOME")) {
        path = format!("{home}/{rest}");
    }
    !path.ends_with('/') && shell.absolute_path(Path::new(&path)).is_dir()
}

/// Inizio comune a tutti.
fn common(names: &[String]) -> Option<&str> {
    let (first, others) = names.split_first()?;
    let mut length = first.len();
    for other in others {
        let same = first.char_indices().zip(other.chars());
        let same = same.take_while(|((_, a), b)| a == b);
        length = length.min(
            same.map(|((index, a), _)| index + a.len_utf8())
                .last()
                .unwrap_or(0),
        );
    }
    first.get(..length)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use brush_builtins::{BuiltinSet, ShellBuilderExt};

    use super::*;

    #[tokio::test]
    async fn names_with_spaces_are_completed() {
        let folder = std::env::temp_dir().join(format!("nova-completa-{}", std::process::id()));
        fs::create_dir_all(folder.join("Viaggi")).unwrap();
        for name in ["lettera uno.txt", "lettera due.txt", "spesa.txt"] {
            fs::write(folder.join(name), "").unwrap();
        }
        let mut shell = Shell::builder_with_extensions::<Extensions>()
            .default_builtins(BuiltinSet::BashMode)
            .working_dir(folder.clone())
            .build()
            .await
            .unwrap();
        for (written, expected, count) in [
            ("cat sp", "cat spesa.txt ", 0),
            ("cd Vi", "cd Viaggi/", 0),
            ("cat le", r"cat lettera\ ", 2),
            (r"cat lettera\ u", r"cat lettera\ uno.txt ", 0),
            ("cat inesistente", "cat inesistente", 0),
        ] {
            let mut editor = Editor::new(80, Vec::new());
            editor.start("$ ", false);
            for byte in written.bytes() {
                editor.feed(byte);
            }
            let proposals = complete(&mut shell, &mut editor).await.unwrap();
            assert_eq!(editor.line().0, expected, "{written}");
            assert_eq!(proposals.len(), count, "{written}");
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[tokio::test]
    async fn a_loop_goes_on_in_the_next_line() {
        let shell = Shell::builder_with_extensions::<Extensions>();
        let shell = shell.build().await.unwrap();
        for incomplete in [
            "for x in 1 2; do",
            "echo 'a",
            "if true",
            "cat <<FINE\nuno",
            "ls |",
        ] {
            assert!(is_incomplete(&shell, incomplete), "{incomplete}");
        }
        for complete in ["", "ls", "for x in 1; do echo; done", "echo )"] {
            assert!(!is_incomplete(&shell, complete), "{complete}");
        }
    }
}
