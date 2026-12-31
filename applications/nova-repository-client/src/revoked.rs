//! Se il certificato di un server è stato revocato.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nova_tls::revocation::{Certificate, Place};
use nova_tls::{Client, is_public};

/// Tempo per avere l'elenco, e la sua lunghezza massima: leggerlo occupa sette volte tanto.
const LIST: Duration = Duration::from_secs(10);
const MAX_LIST: usize = 512 << 10;
/// Quanto vale ciò che si sa di un certificato, se l'elenco è arrivato e se no.
const LIFETIME: Duration = Duration::from_hours(1);
const LIFETIME_WITHOUT: Duration = Duration::from_mins(5);
/// Certificati che si ricordano.
const MAX_KNOWN: usize = 8;

/// I certificati che non risultano revocati, e fino a quando non serve controllarli di nuovo. Un pacchetto è di un solo
/// file, ma se ne installano molti dallo stesso server.
static KNOWN: Mutex<Vec<(Certificate, Instant)>> = Mutex::new(Vec::new());

/// Una connessione che non può durare oltre un certo istante.
struct Limited {
    stream: TcpStream,
    end: Instant,
}

impl Limited {
    fn left(&self) -> io::Result<Option<Duration>> {
        let left = self.end.saturating_duration_since(Instant::now());
        // Un'attesa nulla vorrebbe dire senza limite.
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(Some(left))
    }
}

impl Read for Limited {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(target)
    }
}

impl Write for Limited {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Si collega a chi pubblica un elenco. Il suo indirizzo lo ha scritto un altro: non può portare nella rete di casa.
pub(crate) fn dial(place: &Place) -> io::Result<TcpStream> {
    let mut addresses = (place.host.as_str(), place.port).to_socket_addrs()?;
    let address = addresses.find(|address| is_public(address.ip()));
    TcpStream::connect_timeout(&address.ok_or(ErrorKind::NotFound)?, LIST)
}

/// Rifiuta un certificato revocato. Se l'autorità non pubblica un elenco, o se non arriva, ci si fida, come fa NOVA
/// Browser: ciò che si scarica è comunque firmato da chi gestisce l'archivio.
pub(crate) fn check(
    client: &Client,
    certificate: Certificate,
    dial: impl FnOnce(&Place) -> io::Result<TcpStream>,
) -> io::Result<()> {
    let Some(place) = certificate.list() else {
        return Ok(());
    };
    let now = Instant::now();
    {
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|(_, end)| now < *end);
        if known.iter().any(|(other, _)| *other == certificate) {
            return Ok(());
        }
    }
    let is_revoked = dial(&place).ok().and_then(|stream| {
        let end = now + LIST;
        client.ask_list(&certificate, &place, &mut Limited { stream, end }, MAX_LIST)
    });
    let lifetime = match is_revoked {
        Some(true) => {
            let reason = "certificato revocato";
            return Err(io::Error::new(ErrorKind::InvalidData, reason));
        }
        Some(false) => LIFETIME,
        None => LIFETIME_WITHOUT,
    };
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if known.len() == MAX_KNOWN {
        known.remove(0);
    }
    known.push((certificate, now + lifetime));
    Ok(())
}
