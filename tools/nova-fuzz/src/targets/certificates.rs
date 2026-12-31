//! Certificati e firme presentati da un server prima che sia riconosciuto.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::sync::Arc;
use std::time::Duration;

use nova_net_simulator::tls::{AUTHORITY, CERTIFICATE, INTERMEDIATE, VALID};
use rustls::RootCertStore;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "certificati",
        seeds: || {
            let revoked =
                include_bytes!("../../../../network/nova-net-simulator/certificates/revocato.der");
            vec![
                join(&[CERTIFICATE, INTERMEDIATE]),
                join(&[revoked, INTERMEDIATE]),
            ]
        },
        run: verify_certificates,
        is_fixed: false,
    },
    Target {
        name: "firme",
        seeds: signatures,
        run: verify_signatures,
        is_fixed: false,
    },
];

/// Unisce due parti: la prima è preceduta dalla propria lunghezza.
fn join(parts: &[&[u8]; 2]) -> Vec<u8> {
    let length = parts[0].len() as u16;
    [&length.to_le_bytes()[..], parts[0], parts[1]].concat()
}

fn split(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, data) = data.split_first_chunk()?;
    data.split_at_checked(usize::from(u16::from_le_bytes(*length)))
}

fn verify_certificates(data: &[u8]) {
    let Some((own, other)) = split(data) else {
        return;
    };
    // Si legge solo dopo la verifica, ma chi garantisce potrebbe avere scritto qualsiasi cosa.
    if let Some(place) = nova_tls::revocation::find_list(own) {
        assert!(!place.host.is_empty() && place.path.starts_with('/'));
    }
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(AUTHORITY)).unwrap();
    let provider = Arc::new(nova_tls::provider());
    let verifier = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
        .build()
        .unwrap();
    // Nel 2026, quando i certificati sono validi.
    let now = UnixTime::since_unix_epoch(Duration::from_secs(1_798_000_000));
    let result = verifier.verify_server_cert(
        &CertificateDer::from(own),
        &[CertificateDer::from(other)],
        &ServerName::try_from(VALID).unwrap(),
        &[],
        now,
    );
    assert!(
        result.is_err() || own == CERTIFICATE && other == INTERMEDIATE,
        "certificati alterati accettati"
    );
}

/// Chiave e firma di ogni algoritmo.
fn signatures() -> Vec<Vec<u8>> {
    let bytes = |text: &str| -> Vec<u8> {
        let digits = text.as_bytes().chunks(2);
        digits
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    };
    include_str!("../../../../network/nova-tls/src/firme.txt")
        .lines()
        .map(|line| {
            let mut parts = line.split(' ').skip(1).map(bytes);
            let mut next = || parts.next().unwrap();
            join(&[&next(), &next()])
        })
        .collect()
}

fn verify_signatures(data: &[u8]) {
    let Some((key, signature)) = split(data) else {
        return;
    };
    for algorithm in nova_tls::provider().signature_verification_algorithms.all {
        let result = algorithm.verify_signature(key, b"Messaggio mai firmato", signature);
        assert!(result.is_err(), "firma falsa accettata");
    }
}
