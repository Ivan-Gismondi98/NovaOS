//! Accordo su una chiave che chi ascolta non può ricavare. Ogni connessione ne usa una nuova.

use p256::elliptic_curve::sec1::ToSec1Point;
use rustls::crypto::{ActiveKeyExchange, SharedSecret, SupportedKxGroup};
use rustls::{Error, NamedGroup, PeerMisbehaved};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::random;

const WRONG_KEY: Error = Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare);

/// Curva più usata, e la prima proposta.
#[derive(Debug)]
pub(crate) struct X25519;

/// Per i server che non hanno la prima.
#[derive(Debug)]
pub(crate) struct P256;

impl SupportedKxGroup for X25519 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let mut bytes = Zeroizing::new([0; 32]);
        random(&mut *bytes)?;
        let secret = StaticSecret::from(*bytes);
        let public = PublicKey::from(&secret);
        Ok(Box::new(ActiveX25519 { secret, public }))
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

struct ActiveX25519 {
    secret: StaticSecret,
    public: PublicKey,
}

impl ActiveKeyExchange for ActiveX25519 {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let peer: [u8; 32] = peer.try_into().map_err(|_| WRONG_KEY)?;
        let shared = self.secret.diffie_hellman(&PublicKey::from(peer));
        // Con alcune chiavi il risultato è sempre zero, e quindi noto a tutti: RFC 8446, cap. 7.4.2.
        if !shared.was_contributory() {
            return Err(WRONG_KEY);
        }
        Ok(SharedSecret::from(&shared.as_bytes()[..]))
    }

    fn pub_key(&self) -> &[u8] {
        self.public.as_bytes()
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

impl SupportedKxGroup for P256 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let mut bytes = Zeroizing::new([0; 32]);
        // Circa una volta su 2^32 i numeri casuali non sono una chiave valida.
        let secret = loop {
            random(&mut *bytes)?;
            if let Ok(secret) = p256::SecretKey::from_slice(&*bytes) {
                break secret;
            }
        };
        let public = secret.public_key().to_sec1_point(false).as_bytes().to_vec();
        Ok(Box::new(ActiveP256 { secret, public }))
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::secp256r1
    }
}

struct ActiveP256 {
    secret: p256::SecretKey,
    public: Vec<u8>,
}

impl ActiveKeyExchange for ActiveP256 {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        // Solo punti per intero, che iniziano con 4: RFC 8446, cap. 4.2.8.2.
        if peer.first() != Some(&4) {
            return Err(WRONG_KEY);
        }
        // Verifica anche che il punto sia sulla curva.
        let peer = p256::PublicKey::from_sec1_bytes(peer).map_err(|_| WRONG_KEY)?;
        let shared = p256::ecdh::diffie_hellman(self.secret.to_nonzero_scalar(), peer.as_affine());
        Ok(SharedSecret::from(&shared.raw_secret_bytes()[..]))
    }

    fn pub_key(&self) -> &[u8] {
        &self.public
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::secp256r1
    }
}
