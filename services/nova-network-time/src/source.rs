//! Chiede l'ora a un server.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use nova_clock_client::network::Failure;
use nova_net_client::{Error as NetworkError, Network, Stream};
use nova_nts::{Error, KEY_PORT, MAX_PACKET, Query, Sample, agree};
use nova_tls::revocation::Certificate;
use nova_tls::{Client, is_public};

/// Attesa della traduzione di un nome: il servizio di rete prova più traduttori.
const SEARCH: Duration = Duration::from_secs(20);
/// Tempo per collegarsi e accordarsi sulle chiavi.
const AGREEMENT: Duration = Duration::from_secs(15);
/// Tempo per avere l'elenco dei certificati revocati, e la sua lunghezza massima: leggerlo occupa sette volte tanto.
const LIST: Duration = Duration::from_secs(10);
const MAX_LIST: usize = 512 << 10;
/// Attesa della risposta. Una che arriva dopo non si potrebbe usare.
const ANSWER: Duration = Duration::from_secs(4);
/// Indirizzi che si provano, tra quelli dello stesso nome.
const MAX_ADDRESSES: usize = 2;

/// Una connessione che non può durare oltre un certo istante.
struct Limited {
    stream: Stream,
    end: Duration,
}

fn failed(error: NetworkError) -> io::Error {
    match error {
        NetworkError::TimedOut => ErrorKind::TimedOut,
        _ => ErrorKind::ConnectionAborted,
    }
    .into()
}

impl Limited {
    fn left(&self) -> Option<Duration> {
        Some(self.end.saturating_sub(nova_rt::now()))
    }
}

impl Read for Limited {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let left = self.left();
        self.stream.receive(target, left).map_err(failed)
    }
}

impl Write for Limited {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let left = self.left();
        self.stream.send(data, left).map_err(failed)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn explain(error: Error) -> Failure {
    match error {
        Error::Network => Failure::Network,
        Error::Certificate => Failure::Certificate,
        Error::Date => Failure::Date,
        Error::Forged => Failure::Forged,
        Error::Server => Failure::Server,
    }
}

/// Millisecondi da aggiungere alla data del computer.
pub(crate) fn ask(network: &Network, client: &Client, name: &str) -> Result<i64, Failure> {
    let mut failure = Failure::Network;
    for address in resolve(network, name)? {
        match ask_at(network, client, name, address) {
            Ok(sample) => return Ok(sample.offset),
            Err(error) => failure = explain(error),
        }
        // Un indirizzo può non funzionare più; ogni altro motivo riguarda il server.
        if failure != Failure::Network {
            break;
        }
    }
    Err(failure)
}

fn resolve(network: &Network, name: &str) -> Result<Vec<IpAddr>, Failure> {
    let lookup = network.resolve(name);
    let found = lookup.and_then(|lookup| lookup.wait(Some(SEARCH)));
    let found = found.map_err(|_| Failure::Network)?;
    Ok(found
        .as_slice()
        .iter()
        .copied()
        .take(MAX_ADDRESSES)
        .collect())
}

fn ask_at(
    network: &Network,
    client: &Client,
    name: &str,
    address: IpAddr,
) -> Result<Sample, Error> {
    let end = nova_rt::now() + AGREEMENT;
    let remote = SocketAddr::new(address, KEY_PORT);
    let stream = network.connect(remote, Some(AGREEMENT));
    let stream = stream.map_err(|_| Error::Network)?;
    let agreement = agree(client, name, Limited { stream, end })?;
    let certificate = agreement.certificate.as_ref();
    if certificate.and_then(|certificate| is_revoked(network, client, certificate)) == Some(true) {
        return Err(Error::Certificate);
    }
    // Il server può affidare l'ora a un altro computer.
    let address = match &agreement.server {
        None => address,
        Some(other) => match other.parse() {
            Ok(address) => address,
            Err(_) => {
                let found = resolve(network, other).map_err(|_| Error::Network)?;
                *found.first().ok_or(Error::Network)?
            }
        },
    };
    let remote = SocketAddr::new(address, agreement.port);
    let mut random = [0; 56];
    nova_rt::random(&mut random).map_err(|_| Error::Server)?;
    talk(network, &Query::new(agreement, &random)?, remote).unwrap_or(Err(Error::Network))
}

/// `None` se l'autorità non lo dice, o se il suo elenco non arriva: allora ci si fida, come fa NOVA Browser.
fn is_revoked(network: &Network, client: &Client, certificate: &Certificate) -> Option<bool> {
    let place = certificate.list()?;
    let addresses = match place.host.parse() {
        Ok(address) => vec![address],
        Err(_) => resolve(network, &place.host).ok()?,
    };
    let address = addresses.into_iter().find(|address| is_public(*address))?;
    let end = nova_rt::now() + LIST;
    let stream = network.connect(SocketAddr::new(address, place.port), Some(LIST));
    let mut stream = Limited {
        stream: stream.ok()?,
        end,
    };
    client.ask_list(certificate, &place, &mut stream, MAX_LIST)
}

/// L'errore esterno riguarda il servizio di rete.
fn talk(
    network: &Network,
    query: &Query,
    remote: SocketAddr,
) -> Result<Result<Sample, Error>, NetworkError> {
    let any: IpAddr = match remote.ip() {
        IpAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        IpAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let (mut port, channel) = network.bind(SocketAddr::new(any, 0))?;
    let Some(date) = nova_rt::date() else {
        return Ok(Err(Error::Date));
    };
    let start = nova_rt::now();
    port.send(query.packet(), remote)?;
    let mut result = Err(Error::Network);
    let mut data = [0; MAX_PACKET];
    loop {
        while let Some((length, sender)) = port.receive(&mut data)? {
            let elapsed = nova_rt::now() - start;
            if sender != remote {
                continue;
            }
            match query.read(&data[..length], date, elapsed) {
                // Chi si trova sul percorso può inviare la propria prima di quella vera.
                Err(Error::Forged) => result = Err(Error::Forged),
                other => return Ok(other),
            }
        }
        let left = ANSWER.saturating_sub(nova_rt::now() - start);
        if left.is_zero() || channel.receive(&mut [], Some(left)).is_err() {
            return Ok(result);
        }
    }
}
