//! `ls`.

use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::arguments::Arguments;
use crate::time::Moment;
use crate::{Context, Outcome};

struct Choices(Arguments);

struct Item {
    name: OsString,
    path: PathBuf,
    metadata: Option<Metadata>,
}

impl Item {
    fn is_folder(&self) -> bool {
        self.metadata.as_ref().is_some_and(Metadata::is_dir)
    }

    fn length(&self) -> u64 {
        self.metadata.as_ref().map_or(0, Metadata::len)
    }

    fn time(&self) -> Option<SystemTime> {
        self.metadata.as_ref()?.modified().ok()
    }
}

/// `ls [-a] [-A] [-d] [-F] [-h] [-l] [-p] [-r] [-R] [-S] [-t] [-1] [FILE...]`
pub fn ls(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let choices = [
        ('a', "all", false),
        ('A', "almost-all", false),
        ('d', "directory", false),
        ('F', "classify", false),
        ('h', "human-readable", false),
        ('l', "", false),
        ('p', "", false),
        ('r', "reverse", false),
        ('R', "recursive", false),
        ('S', "", false),
        ('t', "", false),
        ('1', "", false),
    ];
    let choices = Choices(Arguments::parse(arguments, &choices)?);
    let names = match &*choices.0.names {
        [] => vec![OsString::from(".")],
        names => names.to_vec(),
    };
    let has_many = names.len() > 1;
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for name in names {
        let path = PathBuf::from(&name);
        match fs::metadata(&path) {
            Ok(metadata) => {
                let is_folder = metadata.is_dir() && !choices.0.has('d');
                let item = Item {
                    name,
                    path,
                    metadata: Some(metadata),
                };
                if is_folder {
                    folders.push(item);
                } else {
                    files.push(item);
                }
            }
            Err(error) => context.report_file(&path, &error),
        }
    }
    choices.sort(&mut files);
    choices.sort(&mut folders);
    let mut is_first = files.is_empty();
    choices.show(context, &files)?;
    let has_titles = has_many || choices.0.has('R');
    // Dall'ultima: ognuna può aggiungere quelle che contiene.
    let mut waiting: Vec<_> = folders.into_iter().rev().map(|item| item.path).collect();
    while let Some(path) = waiting.pop() {
        let mut items = match read(&path, &choices) {
            Ok(items) => items,
            Err(error) => {
                context.report_file(&path, &error);
                continue;
            }
        };
        if has_titles {
            let space = if is_first { "" } else { "\n" };
            writeln!(context.output, "{space}{}:", path.display())?;
        }
        is_first = false;
        choices.sort(&mut items);
        choices.show(context, &items)?;
        if choices.0.has('R') {
            let inner = items.iter().rev();
            let inner =
                inner.filter(|item| item.is_folder() && item.name != "." && item.name != "..");
            waiting.extend(inner.map(|item| item.path.clone()));
        }
    }
    Ok(())
}

fn read(folder: &Path, choices: &Choices) -> io::Result<Vec<Item>> {
    let item = |name: OsString| {
        let path = folder.join(&name);
        let metadata = fs::symlink_metadata(&path).ok();
        Item {
            name,
            path,
            metadata,
        }
    };
    let has_all = choices.0.last(&['a', 'A']);
    let mut items = Vec::new();
    if has_all == Some('a') {
        items.extend([".", ".."].map(|name| item(name.into())));
    }
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name();
        if has_all.is_some() || !name.as_encoded_bytes().starts_with(b".") {
            items.push(item(name));
        }
    }
    Ok(items)
}

impl Choices {
    fn sort(&self, items: &mut [Item]) {
        items.sort_by(|a, b| a.name.cmp(&b.name));
        match self.0.last(&['S', 't']) {
            Some('S') => items.sort_by_key(|item| std::cmp::Reverse(item.length())),
            Some(_) => items.sort_by_key(|item| std::cmp::Reverse(item.time())),
            None => {}
        }
        if self.0.has('r') {
            items.reverse();
        }
    }

    fn show(&self, context: &mut Context, items: &[Item]) -> io::Result<()> {
        let sizes: Vec<_> = items.iter().map(|item| self.size(item)).collect();
        let width = sizes.iter().map(String::len).max().unwrap_or(0);
        for (item, size) in items.iter().zip(sizes) {
            if self.0.last(&['l', '1']) == Some('l') {
                let kind = match &item.metadata {
                    Some(metadata) if metadata.is_dir() => 'd',
                    Some(metadata) if metadata.is_file() => '-',
                    _ => '?',
                };
                let time = item.time().map(Moment::new);
                let time = time.map_or_else(|| " ".repeat(16), |time| time.short());
                write!(context.output, "{kind} {size:>width$} {time} ")?;
            }
            let has_mark = self.0.has('F') || self.0.has('p');
            let mark = if has_mark && item.is_folder() {
                "/"
            } else {
                ""
            };
            writeln!(context.output, "{}{mark}", shown(&item.name))?;
        }
        Ok(())
    }

    fn size(&self, item: &Item) -> String {
        if item.is_folder() {
            // La dimensione di una cartella non dice quanto contiene.
            return "-".into();
        }
        let length = item.length();
        if !self.0.has('h') || length < 1024 {
            return length.to_string();
        }
        let mut size = length as f64;
        let mut units = "BKMGT".chars();
        let mut unit = units.next();
        while size >= 1024.0 {
            size /= 1024.0;
            unit = units.next().or(unit);
        }
        // Arrotondate per eccesso, come in GNU.
        let unit = unit.unwrap_or('T');
        let tenths = (size * 10.0).ceil() / 10.0;
        if tenths < 10.0 {
            format!("{tenths:.1}{unit}")
        } else {
            format!("{:.0}{unit}", size.ceil())
        }
    }
}

/// Il nome di un file non deve poter comandare il terminale.
fn shown(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    let shown = |character: char| {
        if character.is_control() {
            '?'
        } else {
            character
        }
    };
    name.chars().map(shown).collect()
}
