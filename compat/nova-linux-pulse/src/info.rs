//! Risposte a chi chiede com'è fatto il computer: un'uscita, un ingresso e i flussi di questo programma.

use core::time::Duration;

use crate::format;
use crate::server::{Failure, Problem, Server, command, position};
use crate::streams::{Card, Description, NORMAL, Output};
use crate::tags::{NONE, Reader, Specification, Writer};

/// Numero dell'unico programma.
pub(crate) const CLIENT: u32 = 0;
/// Numero dell'unico dispositivo di ciascun verso.
pub(crate) const DEVICE: u32 = 0;
pub(crate) const OUTPUT: &str = "nova_uscita";
pub(crate) const INPUT: &str = "nova_ingresso";
const DEFAULT_OUTPUT: &str = "@DEFAULT_SINK@";
const DEFAULT_INPUT: &str = "@DEFAULT_SOURCE@";
const DRIVER: &str = "nova";
/// Come suona NOVA OS.
const NATIVE: Specification = Specification {
    code: 3,
    channels: 2,
    rate: 48_000,
};

/// Controlla il dispositivo chiesto, con il numero o con il nome. `name` è quello che esiste.
pub(crate) fn check_device(
    (index, wanted): (u32, Option<&str>),
    name: &str,
) -> Result<(), Problem> {
    let is_known = match wanted {
        Some(wanted) => {
            let default = if name == OUTPUT {
                DEFAULT_OUTPUT
            } else {
                DEFAULT_INPUT
            };
            wanted == name || wanted == default
        }
        None => matches!(index, DEVICE | NONE),
    };
    is_known.then_some(()).ok_or(Problem::NoEntity)
}

pub(crate) fn answer<C: Card>(
    server: &Server<C>,
    command: u32,
    reader: &mut Reader<'_>,
    writer: &mut Writer,
) -> Result<(), Failure> {
    match command {
        command::SERVER => {
            writer
                .text("NOVA OS")
                .text("16.1")
                .text("utente")
                .text("nova")
                .specification(NATIVE)
                .text(OUTPUT)
                .text(INPUT)
                .number(0)
                .channels(format::positions(NATIVE.channels));
        }
        command::FIND_OUTPUT | command::FIND_INPUT => {
            let name = if command == command::FIND_OUTPUT {
                OUTPUT
            } else {
                INPUT
            };
            check_device((NONE, Some(reader.text()?.unwrap_or_default())), name)?;
            writer.number(DEVICE);
        }
        command::OUTPUT | command::INPUT => {
            let device = (reader.number()?, reader.text()?);
            let name = if command == command::OUTPUT {
                OUTPUT
            } else {
                INPUT
            };
            check_device(device, name)?;
            write_device(writer, name);
        }
        command::OUTPUTS => write_device(writer, OUTPUT),
        command::INPUTS => write_device(writer, INPUT),
        command::CLIENT | command::CLIENTS => {
            if command == command::CLIENT && reader.number()? != CLIENT {
                return Err(Problem::NoEntity.into());
            }
            let mut names = server.properties.iter();
            let name = names.find(|(key, _)| key == "application.name");
            let name = name.and_then(|(_, name)| core::str::from_utf8(name).ok());
            writer
                .number(CLIENT)
                .text(name.unwrap_or_default())
                .number(NONE)
                .text(DRIVER)
                .properties(&server.properties);
        }
        command::PLAYING => {
            let position = position(&server.playing, reader.number()?)?;
            write_playing(server, position, writer);
        }
        command::ALL_PLAYING => {
            for position in 0..server.playing.len() {
                write_playing(server, position, writer);
            }
        }
        command::RECORDING => {
            let position = position(&server.recording, reader.number()?)?;
            write_recording(&server.recording[position].description, writer);
        }
        command::ALL_RECORDING => {
            for recording in &server.recording {
                write_recording(&recording.description, writer);
            }
        }
        command::STATISTICS => {
            for _ in 0..5 {
                writer.number(0);
            }
        }
        // Non ce ne sono.
        command::MODULES | command::SAMPLES | command::CARDS => {}
        command::MODULE | command::SAMPLE | command::CARD => {
            return Err(Problem::NoEntity.into());
        }
        _ => return Err(Problem::NotSupported.into()),
    }
    Ok(())
}

/// Le uscite e gli ingressi si descrivono allo stesso modo.
fn write_device(writer: &mut Writer, name: &str) {
    /// Sa dire quanto ritardo c'è.
    const KNOWS_DELAY: u32 = 2;
    const IDLE: u32 = 1;
    let description = if name == OUTPUT {
        "Uscita audio"
    } else {
        "Microfono"
    };
    let (encoding, properties) = format::describe(NATIVE);
    writer
        .number(DEVICE)
        .text(name)
        .text(description)
        .specification(NATIVE)
        .channels(format::positions(NATIVE.channels))
        .number(NONE)
        .volumes(&[NORMAL; 2])
        .boolean(false)
        // Non si può registrare ciò che suona il computer.
        .number(NONE)
        .no_text()
        .duration(Duration::ZERO)
        .text(DRIVER)
        .number(KNOWS_DELAY)
        .properties(&[])
        .duration(Duration::ZERO)
        .volume(NORMAL)
        .number(IDLE)
        .number(NORMAL + 1)
        .number(NONE)
        // Nessuna presa da scegliere.
        .number(0)
        .no_text()
        .byte(1)
        .format(encoding, &properties);
}

fn write_playing<C: Card>(server: &Server<C>, position: usize, writer: &mut Writer) {
    let playing = &server.playing[position];
    let description = &playing.description;
    let delay = playing.output.waiting().unwrap_or(0);
    let (encoding, properties) = format::describe(description.samples);
    write_stream(description, writer);
    writer
        .volumes(&playing.volumes)
        .duration(Duration::ZERO)
        .duration(description.duration(delay))
        .text("nova")
        .text(DRIVER)
        .boolean(playing.is_muted)
        .properties(&description.properties)
        .boolean(description.is_paused)
        .boolean(true)
        .boolean(true)
        .format(encoding, &properties);
}

fn write_recording(description: &Description, writer: &mut Writer) {
    let (encoding, properties) = format::describe(description.samples);
    write_stream(description, writer);
    writer
        .duration(Duration::ZERO)
        .duration(Duration::ZERO)
        .text("nova")
        .text(DRIVER)
        .properties(&description.properties)
        .boolean(description.is_paused)
        .volumes(&[NORMAL; 2][..description.samples.channels.into()])
        .boolean(false)
        .boolean(true)
        // Il volume del microfono si regola dalle Impostazioni.
        .boolean(false)
        .format(encoding, &properties);
}

fn write_stream(description: &Description, writer: &mut Writer) {
    let samples = description.samples;
    writer
        .number(description.index)
        .text(&description.name())
        .number(NONE)
        .number(CLIENT)
        .number(DEVICE)
        .specification(samples)
        .channels(format::positions(samples.channels));
}
