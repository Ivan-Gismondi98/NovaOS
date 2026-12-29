//! `cat`, `wc` e `sort`.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};

use crate::arguments::Arguments;
use crate::{Context, Outcome};

/// Un file, o l'ingresso con il nome `-`.
pub(crate) fn open(name: &OsStr) -> io::Result<Box<dyn Read>> {
    if name == "-" {
        return Ok(Box::new(io::stdin()));
    }
    let file = File::open(name)?;
    if file.metadata()?.is_dir() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    Ok(Box::new(file))
}

/// Legge a pezzi. `None` se la lettura non è riuscita, e il problema è già stato riferito.
pub(crate) fn read(
    context: &mut Context,
    name: &OsStr,
    input: &mut impl Read,
    buffer: &mut [u8],
) -> Option<usize> {
    loop {
        match input.read(buffer) {
            Ok(count) => return Some(count),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                context.report_file(name, &error);
                return None;
            }
        }
    }
}

const CHUNK: usize = 64 << 10;

/// `cat [-n] [FILE...]`
pub fn cat(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let arguments = Arguments::parse(arguments, &[('n', "number", false)])?;
    let has_numbers = arguments.has('n');
    let mut buffer = vec![0; CHUNK];
    let mut line = 0;
    let mut is_start = true;
    for name in arguments.names_or_input() {
        let mut input = match open(name) {
            Ok(input) => input,
            Err(error) => {
                context.report_file(name, &error);
                continue;
            }
        };
        while let Some(count @ 1..) = read(context, name, &mut input, &mut buffer) {
            if !has_numbers {
                context.output.write_all(&buffer[..count])?;
            } else {
                for part in buffer[..count].split_inclusive(|byte| *byte == b'\n') {
                    if is_start {
                        line += 1;
                        write!(context.output, "{line:6}\t")?;
                    }
                    context.output.write_all(part)?;
                    is_start = part.ends_with(b"\n");
                }
            }
            // Chi scrive dal vivo vede subito la risposta.
            context.output.flush()?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Counts {
    lines: u64,
    words: u64,
    characters: u64,
    bytes: u64,
}

impl Counts {
    fn add(&mut self, other: Self) {
        self.lines += other.lines;
        self.words += other.words;
        self.characters += other.characters;
        self.bytes += other.bytes;
    }
}

/// `wc [-c] [-l] [-m] [-w] [FILE...]`
pub fn wc(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let choices = [
        ('c', "bytes", false),
        ('l', "lines", false),
        ('m', "chars", false),
        ('w', "words", false),
    ];
    let arguments = Arguments::parse(arguments, &choices)?;
    let mut shown: Vec<_> = ['l', 'w', 'm', 'c']
        .into_iter()
        .filter(|letter| arguments.has(*letter))
        .collect();
    if shown.is_empty() {
        shown = vec!['l', 'w', 'c'];
    }
    let names = arguments.names_or_input();
    let width = if names.len() == 1 && shown.len() == 1 {
        1
    } else {
        width(&names)
    };
    let mut total = Counts::default();
    let show = |context: &mut Context, counts: Counts, name: &OsStr| -> io::Result<()> {
        let numbers: Vec<_> = shown
            .iter()
            .map(|letter| match letter {
                'l' => counts.lines,
                'w' => counts.words,
                'm' => counts.characters,
                _ => counts.bytes,
            })
            .map(|number| format!("{number:width$}"))
            .collect();
        write!(context.output, "{}", numbers.join(" "))?;
        if !arguments.names.is_empty() {
            write!(context.output, " {}", name.display())?;
        }
        writeln!(context.output)
    };
    for name in &names {
        match open(name) {
            Ok(mut input) => {
                let counts = count(context, name, &mut input);
                total.add(counts);
                show(context, counts, name)?;
            }
            Err(error) => context.report_file(name, &error),
        }
    }
    if names.len() > 1 {
        show(context, total, OsStr::new("total"))?;
    }
    Ok(())
}

/// Colonne larghe quanto la somma delle dimensioni, come in GNU. Se una dimensione non è nota, 7.
fn width(names: &[&OsStr]) -> usize {
    let mut total = 0;
    for name in names {
        match File::open(name).and_then(|file| file.metadata()) {
            Ok(metadata) if metadata.is_file() => total += metadata.len(),
            Err(_) if *name != "-" => {}
            _ => return 7,
        }
    }
    total.to_string().len()
}

fn count(context: &mut Context, name: &OsStr, input: &mut impl Read) -> Counts {
    let mut counts = Counts::default();
    let mut buffer = vec![0; CHUNK];
    let mut is_word = false;
    while let Some(count @ 1..) = read(context, name, input, &mut buffer) {
        counts.bytes += count as u64;
        for byte in &buffer[..count] {
            counts.lines += u64::from(*byte == b'\n');
            // I byte successivi al primo di un carattere non ne iniziano un altro.
            counts.characters += u64::from(byte & 0xc0 != 0x80);
            let is_space = matches!(byte, b' ' | b'\t'..=b'\r');
            counts.words += u64::from(!is_space && !is_word);
            is_word = !is_space;
        }
    }
    counts
}

/// `sort [-n] [-r] [-u] [FILE...]`
pub fn sort(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let choices = [
        ('n', "numeric-sort", false),
        ('r', "reverse", false),
        ('u', "unique", false),
    ];
    let arguments = Arguments::parse(arguments, &choices)?;
    let mut lines = Vec::new();
    for name in arguments.names_or_input() {
        let read = open(name).and_then(|input| {
            for line in BufReader::new(input).split(b'\n') {
                lines.push(line?);
            }
            Ok(())
        });
        if let Err(error) = read {
            // Un risultato senza una parte delle righe sembrerebbe completo.
            context.report_file(name, &error);
            return Ok(());
        }
    }
    let is_numeric = arguments.has('n');
    let is_unique = arguments.has('u');
    let order = |a: &Vec<u8>, b: &Vec<u8>| {
        if is_numeric {
            number(a).total_cmp(&number(b))
        } else {
            a.cmp(b)
        }
    };
    let is_reversed = arguments.has('r');
    lines.sort_by(|a, b| {
        // A parità di numero decide il testo, tranne se si vuole una riga sola per numero.
        let last = if is_unique {
            std::cmp::Ordering::Equal
        } else {
            a.cmp(b)
        };
        let order = order(a, b).then(last);
        if is_reversed { order.reverse() } else { order }
    });
    if is_unique {
        lines.dedup_by(|a, b| order(a, b).is_eq());
    }
    for line in lines {
        context.output.write_all(&line)?;
        context.output.write_all(b"\n")?;
    }
    Ok(())
}

/// Il numero con cui comincia una riga, o zero.
fn number(line: &[u8]) -> f64 {
    let line = line.trim_ascii_start();
    let has_sign = line.first() == Some(&b'-');
    let mut has_point = false;
    let length = line[usize::from(has_sign)..]
        .iter()
        .take_while(|byte| {
            let is_point = **byte == b'.' && !has_point;
            has_point |= is_point;
            byte.is_ascii_digit() || is_point
        })
        .count();
    let text = str::from_utf8(&line[..length + usize::from(has_sign)]);
    // Più uno zero positivo: -0 e 0 sono uguali.
    text.ok().and_then(|text| text.parse().ok()).unwrap_or(0.0) + 0.0
}
