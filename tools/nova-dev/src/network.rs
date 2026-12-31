//! Rete simulata per la macchina virtuale, collegata a QEMU con un socket locale. Nessun contatto con la
//! rete del computer.
//!
//! QEMU fa precedere ogni pacchetto dalla sua lunghezza, su quattro byte. Il cavo si scollega con i
//! comandi di `qmp`.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::mem;
use std::net::Ipv4Addr;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use nova_browser_network::Local;
use nova_net_simulator::Router;
use nova_net_simulator::sites::{BANK, LISTS, OLD, SHOP, Sites};
use nova_net_simulator::{hidden, time, tls};

use crate::Error;
use crate::qmp::{self, Qmp};
use crate::{repository, volume};

/// Lo stesso valore è in userland/nova-permissions-test, `connections.rs`: vanno cambiati insieme.
const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
/// Nome della scheda per QEMU.
pub(crate) const CARD: &str = "scheda0";
/// Ciò che la rete ha visto: i pacchetti passati fuori dalla VPN, oppure le visite ai siti.
const REPORT: &str = "rete.txt";
/// Oltre questa lunghezza QEMU non sta seguendo il protocollo.
const MAX_LENGTH: usize = 65_536;

pub(crate) fn path(directory: &Path) -> PathBuf {
    directory.join("rete.sock")
}

/// Rete di QEMU con un solo computer, all'indirizzo 10.0.2.100, che sulla porta 7 rimanda ciò che riceve.
pub(crate) fn echo(name: &str) -> String {
    format!("user,id={name},restrict=on,guestfwd=tcp:10.0.2.100:7-cmd:cat")
}

/// Attende QEMU e gli risponde finché non termina, in un altro thread. Senza `has_v6` ci sono solo indirizzi IPv4, che
/// non cambiano da una prova all'altra.
pub(crate) fn start(directory: &Path, has_v6: bool) -> io::Result<()> {
    let mut router = Router::new(ROUTER).with_lists();
    router.has_v6 = has_v6;
    serve(directory, router)
}

/// Come [`start`], con il server della VPN. Alla fine lascia ciò che ha visto sul cavo a [`check_vpn`].
pub(crate) fn start_vpn(directory: &Path) -> io::Result<()> {
    serve(directory, Router::with_vpn(ROUTER))
}

/// Come [`start`], solo con indirizzi IPv4 e con l'archivio di [`volume::repository_path`] su
/// [`nova_net_simulator::PUBLIC`].
pub(crate) fn start_repository(directory: &Path) -> io::Result<()> {
    let folder = volume::repository_path(directory);
    let answer = move |request: &[u8]| {
        let mut response = Vec::new();
        if let Err(error) = repository::respond_to(&folder, &mut &*request, &mut response) {
            eprintln!("avviso: archivio di prova: {error}");
        }
        response
    };
    let mut router = Router::with_web(ROUTER, Box::new(answer));
    router.has_v6 = false;
    serve(directory, router)
}

/// Come [`start`], solo con indirizzi IPv4 e con i siti di [`Sites`]. Alla fine lascia le loro visite a [`check_sites`].
pub(crate) fn start_sites(directory: &Path) -> io::Result<()> {
    let sites = Sites::start()?;
    let seen = sites.seen.clone();
    let mut router = Router::with_internet(ROUTER, Arc::new(move |_, port| sites.dial(port)));
    router.has_v6 = false;
    serve_then(directory, router, move |_| Some(seen.all()))
}

/// Come [`start`], solo con indirizzi IPv4 e con i siti veri. Ci arriva attraverso l'intermediario di `HTTPS_PROXY`, che
/// trasporta i dati già cifrati: chi risponde deve dimostrare a NOVA Browser di essere il sito.
pub(crate) fn start_real_sites(directory: &Path) -> Result<(), Error> {
    let internet = Local::through_proxy().ok_or("serve HTTPS_PROXY, un intermediario HTTP")?;
    let dial = move |name: &str, port| internet.open(name, port);
    let mut router = Router::with_internet(ROUTER, Arc::new(dial));
    router.has_v6 = false;
    Ok(serve(directory, router)?)
}

/// Come [`start_sites`]. Il resoconto dice chi ha potuto leggere il nome di ogni sito, compreso chi osserva il cavo.
pub(crate) fn start_hidden(directory: &Path) -> io::Result<()> {
    let sites = Sites::start()?;
    let names = sites.names.clone();
    let mut router = Router::with_internet(ROUTER, Arc::new(move |_, port| sites.dial(port)));
    router.has_v6 = false;
    // Nelle domande in chiaro ogni parte di un nome è separata dalle altre.
    let watched = [SHOP, OLD, BANK].map(|name| name.split('.').next().unwrap_or(name));
    router.watched = watched.map(|text| (text, false)).into();
    serve_then(directory, router, move |router| {
        let [plain, encrypted] = router.asked_names();
        let plain = plain.iter().map(|name| format!("in chiaro {name}"));
        let encrypted = encrypted.iter().map(|name| format!("cifrato {name}"));
        let seen = router.watched.iter().filter(|(_, is_seen)| *is_seen);
        let seen = seen.map(|(text, _)| format!("sul cavo {text}"));
        Some(
            plain
                .chain(encrypted)
                .chain(names.all())
                .chain(seen)
                .collect(),
        )
    })
}

/// Il nome del negozio lo ha letto solo chi ospita il sito. Gli altri due non lo nascondono, e si deve vedere: altrimenti
/// la prova non dimostrerebbe nulla.
pub(crate) fn check_hidden(directory: &Path) -> Result<(), Error> {
    let report = read_report(directory)?;
    let seen: BTreeSet<_> = report.lines().map(String::from).collect();
    let mut expected = BTreeSet::from([
        format!("visibile {}", hidden::PUBLIC),
        format!("nascosto {SHOP}"),
        format!("visibile {OLD}"),
        format!("visibile {BANK}"),
        "sul cavo vecchio".into(),
        "sul cavo banca".into(),
    ]);
    expected.extend([SHOP, OLD, BANK].map(|name| format!("cifrato {name}")));
    if seen == expected {
        println!("Nome nascosto: visibile solo a chi ospita il sito");
        return Ok(());
    }
    Err(format!("nomi inattesi: {seen:#?}").into())
}

/// Come [`start`], solo con indirizzi IPv4 e con il server dell'ora. L'orologio della macchina virtuale parte due ore
/// indietro.
pub(crate) fn start_time(directory: &Path) -> io::Result<()> {
    serve_time(directory, |router| router.asked_times().into())
}

/// Come [`start_time`]. Il resoconto dice come è stato chiesto ogni nome.
pub(crate) fn start_names(directory: &Path) -> io::Result<()> {
    serve_time(directory, |router| {
        let [plain, encrypted] = router.asked_names();
        let plain = plain.iter().map(|name| format!("in chiaro {name}"));
        let encrypted = encrypted.iter().map(|name| format!("cifrato {name}"));
        plain.chain(encrypted).collect()
    })
}

fn serve_time(
    directory: &Path,
    report: impl Fn(&Router) -> Vec<String> + Send + 'static,
) -> io::Result<()> {
    /// 26 dicembre 2026, 11:30 UTC: vedere [`crate::desktop::clock`].
    const DATE: Duration = Duration::from_secs(1_798_243_200 + 11 * 3600 + 30 * 60);
    let mut router = Router::with_time(ROUTER, DATE);
    router.has_v6 = false;
    serve_then(directory, router, move |router| Some(report(router)))
}

/// Nessun nome deve essere passato in chiaro. Chi ha il certificato sbagliato non ne ha ricevuti. A quello con il certificato
/// revocato si è chiesto solo dov'è l'elenco che lo dice, e a quello vero il server dell'ora.
pub(crate) fn check_names(directory: &Path) -> Result<(), Error> {
    let report = read_report(directory)?;
    let seen: BTreeSet<_> = report.lines().collect();
    let expected = [LISTS, tls::VALID].map(|name| format!("cifrato {name}"));
    if seen == expected.iter().map(String::as_str).collect() {
        return Ok(());
    }
    Err(format!("nomi chiesti inattesi: {seen:#?}").into())
}

/// Il server dell'ora deve aver risposto a ogni nome scelto e a nessun altro. Chi ha un certificato sbagliato non riceve
/// nemmeno la domanda.
pub(crate) fn check_time(directory: &Path) -> Result<(), Error> {
    let report = read_report(directory)?;
    let seen: BTreeSet<_> = report.lines().collect();
    if seen == BTreeSet::from([time::MUTE, time::FORGED, time::ABSURD, tls::VALID]) {
        return Ok(());
    }
    Err(format!("domande inattese al server dell'ora: {seen:#?}").into())
}

/// I siti devono aver ricevuto le visite di `expected`, una per riga, e nessun'altra. Le ripetizioni non contano: dipendono
/// da quanto è veloce il computer.
pub(crate) fn check_sites(directory: &Path, expected: &str) -> Result<(), Error> {
    let report = read_report(directory)?;
    let [seen, expected] = [&*report, expected].map(|text| text.lines().collect::<BTreeSet<_>>());
    let more: Vec<_> = seen.difference(&expected).collect();
    // L'icona di un sito non si chiede se la pagina cambia prima, e la prova interrompe `muto` appena può: su un computer
    // lento anche prima che la richiesta parta.
    let is_certain = |line: &&&str| !line.contains("/favicon.ico") && !line.contains("/muto ");
    let less: Vec<_> = expected.difference(&seen).filter(is_certain).collect();
    if more.is_empty() && less.is_empty() {
        println!("Visite ai siti: {}, come su Linux", seen.len());
        return Ok(());
    }
    Err(format!("visite inattese ai siti: {more:#?}\nmancanti: {less:#?}").into())
}

/// Controlla che nulla sia passato fuori dalla VPN, anche mentre la prova non poteva chiederlo.
pub(crate) fn check_vpn(directory: &Path) -> Result<(), Error> {
    let report = read_report(directory)?;
    if report.is_empty() {
        Ok(())
    } else {
        Err(format!("pacchetti passati fuori dalla VPN:\n{report}").into())
    }
}

fn read_report(directory: &Path) -> io::Result<String> {
    /// Il thread della rete termina poco dopo QEMU.
    const TIMEOUT: Duration = Duration::from_secs(5);
    let start = Instant::now();
    loop {
        match fs::read_to_string(directory.join(REPORT)) {
            Ok(report) => return Ok(report),
            Err(error) if start.elapsed() > TIMEOUT => return Err(error),
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn serve(directory: &Path, router: Router) -> io::Result<()> {
    serve_then(directory, router, |router| {
        router.seen().map(|seen| seen.what.clone())
    })
}

/// Le righe di `report` arrivano a [`read_report`], quando QEMU è terminato.
fn serve_then(
    directory: &Path,
    mut router: Router,
    report: impl FnOnce(&Router) -> Option<Vec<String>> + Send + 'static,
) -> io::Result<()> {
    let path = directory.join(REPORT);
    let listener = UnixListener::bind(self::path(directory))?;
    let control = qmp::path(directory);
    thread::spawn(move || {
        let result = listener
            .accept()
            .and_then(|(stream, _)| run(stream, &control, &mut router))
            .and_then(|()| match report(&router) {
                Some(lines) => write_report(&path, &lines),
                None => Ok(()),
            });
        if let Err(error) = result {
            eprintln!("avviso: rete simulata interrotta: {error}");
        }
    });
    Ok(())
}

/// In un colpo solo: chi legge non deve trovarne una parte.
fn write_report(path: &Path, lines: &[String]) -> io::Result<()> {
    let partial = path.with_extension("parziale");
    fs::write(&partial, lines.join("\n"))?;
    fs::rename(partial, path)
}

fn run(mut stream: UnixStream, control: &Path, router: &mut Router) -> io::Result<()> {
    let start = Instant::now();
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
    let mut control = Qmp::connect(control)?;
    set_cable(&mut control, CARD, false)?;
    thread::sleep(Duration::from_millis(200));
    set_cable(&mut control, CARD, true)
}

/// Collega o scollega il cavo di una scheda di rete.
pub(crate) fn set_cable(control: &mut Qmp, card: &str, is_connected: bool) -> io::Result<()> {
    let arguments = format!(r#"{{"name":"{card}","up":{is_connected}}}"#);
    let command = format!(r#"{{"execute":"set_link","arguments":{arguments}}}"#);
    control.ask(&command).map(drop)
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
