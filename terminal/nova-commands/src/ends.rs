//! `head` e `tail`.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};

use crate::arguments::{Arguments, usage};
use crate::text::open;
use crate::{Context, Failure, Outcome};

/// Quanto mostrare.
#[derive(Clone, Copy)]
enum Amount {
    Lines(u64),
    Bytes(u64),
}

/// `head [-n RIGHE | -c BYTE] [-q] [-v] [FILE...]`
pub fn head(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    show(context, arguments, first)
}

/// `tail [-n RIGHE | -c BYTE] [-q] [-v] [FILE...]`
pub fn tail(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    show(context, arguments, last)
}

type Part = fn(&mut dyn BufRead, Amount, &mut dyn Write) -> io::Result<()>;

fn show(context: &mut Context, mut arguments: Vec<OsString>, part: Part) -> Outcome {
    // La forma breve `-5`.
    if let Some(first) = arguments.first_mut()
        && let Some(count) = first.to_str().and_then(|text| text.strip_prefix('-'))
        && !count.is_empty()
        && count.bytes().all(|byte| byte.is_ascii_digit())
    {
        *first = format!("-n{count}").into();
    }
    let choices = [
        ('n', "lines", true),
        ('c', "bytes", true),
        ('q', "quiet", false),
        ('v', "verbose", false),
    ];
    let arguments = Arguments::parse(arguments, &choices)?;
    let amount = match arguments.last(&['n', 'c']) {
        Some('c') => Amount::Bytes(number(arguments.value('c'))?),
        Some(_) => Amount::Lines(number(arguments.value('n'))?),
        None => Amount::Lines(10),
    };
    let names = arguments.names_or_input();
    let has_titles = match arguments.last(&['q', 'v']) {
        Some(letter) => letter == 'v',
        None => names.len() > 1,
    };
    let mut is_first = true;
    for name in names {
        let input = match open(name) {
            Ok(input) => input,
            Err(error) => {
                context.report_file(name, &error);
                continue;
            }
        };
        if has_titles {
            let space = if is_first { "" } else { "\n" };
            let title = if name == "-" {
                "standard input".into()
            } else {
                name.to_string_lossy()
            };
            writeln!(context.output, "{space}==> {title} <==")?;
        }
        is_first = false;
        let mut input = Input(BufReader::new(input), None);
        let result = part(&mut input, amount, &mut context.output);
        // Un errore di chi legge ferma tutto, uno del file no.
        if let Some(error) = input.1 {
            context.report_file(name, &error);
        } else {
            result?;
        }
    }
    Ok(())
}

/// Ricorda un errore di lettura, per distinguerlo da uno di scrittura.
struct Input(BufReader<Box<dyn Read>>, Option<io::Error>);

impl Read for Input {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl BufRead for Input {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.0.fill_buf().map_err(|error| {
            let kind = error.kind();
            if kind != io::ErrorKind::Interrupted {
                self.1 = Some(error);
            }
            kind.into()
        })
    }

    fn consume(&mut self, count: usize) {
        self.0.consume(count);
    }
}

fn number(text: Option<&str>) -> Result<u64, Failure> {
    let text = text.unwrap_or_default();
    let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let number = text.parse().ok().filter(|_| is_number);
    number.ok_or_else(|| usage(format!("quantità non valida: {text}")))
}

fn first(input: &mut dyn BufRead, amount: Amount, output: &mut dyn Write) -> io::Result<()> {
    match amount {
        Amount::Bytes(mut count) => {
            while count > 0 {
                let part = input.fill_buf()?;
                if part.is_empty() {
                    break;
                }
                let length = part.len().min(usize::try_from(count).unwrap_or(usize::MAX));
                output.write_all(&part[..length])?;
                input.consume(length);
                count -= length as u64;
            }
        }
        Amount::Lines(count) => {
            let mut line = Vec::new();
            for _ in 0..count {
                line.clear();
                if input.read_until(b'\n', &mut line)? == 0 {
                    break;
                }
                output.write_all(&line)?;
            }
        }
    }
    Ok(())
}

fn last(input: &mut dyn BufRead, amount: Amount, output: &mut dyn Write) -> io::Result<()> {
    match amount {
        Amount::Bytes(count) => {
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            let mut kept = VecDeque::new();
            loop {
                let part = input.fill_buf()?;
                if part.is_empty() {
                    break;
                }
                let length = part.len();
                kept.extend(part);
                kept.drain(..kept.len().saturating_sub(count));
                input.consume(length);
            }
            output.write_all(kept.make_contiguous())
        }
        Amount::Lines(count) => {
            let mut kept = VecDeque::new();
            loop {
                let mut line = Vec::new();
                if input.read_until(b'\n', &mut line)? == 0 {
                    break;
                }
                kept.push_back(line);
                if kept.len() as u64 > count {
                    kept.pop_front();
                }
            }
            kept.iter().try_for_each(|line| output.write_all(line))
        }
    }
}
