//! Rete simulata per la macchina virtuale, collegata a QEMU con un socket locale. Nessun contatto con la
//! rete del computer.
//!
//! QEMU fa precedere ogni pacchetto dalla sua lunghezza, su quattro byte. Il cavo si scollega con i comandi
//! di QMP, un oggetto JSON per riga, su un altro socket.

use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::mem;
use std::net::Ipv4Addr;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use nova_net_simulator::Router;

/// Lo stesso valore è in userland/nova-permissions-test, `connections.rs`: vanno cambiati insieme.
const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
/// Nome della scheda per QEMU.
pub(crate) const CARD: &str = "scheda0";
/// Oltre questa lunghezza QEMU non sta seguendo il protocollo.
const MAX_LENGTH: usize = 65_536;

pub(crate) fn path(directory: &Path) -> PathBuf {
    directory.join("rete.sock")
}

/// Socket dei comandi, creato da QEMU.
pub(crate) fn control_path(directory: &Path) -> PathBuf {
    directory.join("comandi.sock")
}

/// Attende QEMU e gli risponde finché non termina, in un altro thread.
pub(crate) fn start(directory: &Path) -> io::Result<()> {
    let listener = UnixListener::bind(path(directory))?;
    let control = control_path(directory);
    thread::spawn(move || {
        let result = listener
            .accept()
            .and_then(|(stream, _)| run(stream, &control));
        if let Err(error) = result {
            eprintln!("avviso: rete simulata interrotta: {error}");
        }
    });
    Ok(())
}

fn run(mut stream: UnixStream, control: &Path) -> io::Result<()> {
    let start = Instant::now();
    let mut router = Router::new(ROUTER);
    let mut pending = Vec::new();
    let mut buffer = [0; 65_536];
    loop {
        let now = start.elapsed();
        while let Some(packet) = take_packet(&mut pending)? {
            router.receive(packet);
        }
        for packet in router.poll(now) {
            let length = packet.len() as u32;
            let result = stream
                .write_all(&length.to_be_bytes())
                .and_then(|()| stream.write_all(&packet));
            match result {
                Err(error) if is_end(&error) => return Ok(()),
                result => result?,
            }
        }
        if mem::take(&mut router.is_unplug_requested) {
            unplug(control)?;
        }
        // Un tempo nullo significherebbe attendere per sempre.
        let timeout = router
            .next_poll(now)
            .map(|time| time.max(Duration::from_micros(100)));
        stream.set_read_timeout(timeout)?;
        match stream.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => pending.extend_from_slice(&buffer[..count]),
            Err(error) if is_end(&error) => return Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
}

/// Scollega il cavo per poco e lo ricollega.
fn unplug(control: &Path) -> io::Result<()> {
    let mut stream = UnixStream::connect(control)?;
    let mut answers = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    // QEMU si presenta per primo.
    answers.read_line(&mut line)?;
    let mut ask = |command: &str| {
        writeln!(stream, "{command}")?;
        line.clear();
        // Possono esserci avvisi prima della risposta.
        while !line.contains("\"return\"") {
            line.clear();
            if answers.read_line(&mut line)? == 0 || line.contains("\"error\"") {
                return Err(io::Error::other(format!("QMP: {command}: {line}")));
            }
        }
        Ok(())
    };
    let set_link =
        |up| format!(r#"{{"execute":"set_link","arguments":{{"name":"{CARD}","up":{up}}}}}"#);
    ask(r#"{"execute":"qmp_capabilities"}"#)?;
    ask(&set_link(false))?;
    thread::sleep(Duration::from_millis(200));
    ask(&set_link(true))
}

/// QEMU è terminato.
fn is_end(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
    )
}

/// Toglie il primo pacchetto, se è arrivato per intero.
fn take_packet(pending: &mut Vec<u8>) -> io::Result<Option<Vec<u8>>> {
    let Some((length, rest)) = pending.split_first_chunk() else {
        return Ok(None);
    };
    let length = u32::from_be_bytes(*length) as usize;
    if length > MAX_LENGTH {
        return Err(io::Error::new(ErrorKind::InvalidData, "lunghezza errata"));
    }
    if rest.len() < length {
        return Ok(None);
    }
    let packet = rest[..length].to_vec();
    pending.drain(..4 + length);
    Ok(Some(packet))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_are_separated_by_their_length() {
        let mut pending = Vec::new();
        for (byte, expected) in [
            (0, None),
            (0, None),
            (0, None),
            (2, None),
            (7, None),
            (8, Some(vec![7, 8])),
        ] {
            pending.push(byte);
            assert_eq!(take_packet(&mut pending).unwrap(), expected);
        }
        assert!(pending.is_empty());
        pending.extend_from_slice(&[0, 0, 0, 0, 0xff, 0, 0, 0]);
        assert_eq!(take_packet(&mut pending).unwrap(), Some(Vec::new()));
        assert!(take_packet(&mut pending).is_err());
    }
}
