//! Chiavi. Quelle segrete si azzerano da sole e non compaiono mai nei messaggi.

use core::fmt;

use base64ct::{Base64, Encoding};
use gotatun_crypto::x25519;
use zeroize::Zeroizing;

/// Chiave segreta di questo computer.
#[derive(Clone)]
pub struct PrivateKey(pub(crate) x25519::StaticSecret);

impl PrivateKey {
    /// Da 32 byte segreti. Una chiave di soli zeri per WireGuard significa «nessuna».
    #[must_use]
    pub fn new(bytes: &[u8; 32]) -> Option<Self> {
        (*bytes != [0; 32]).then(|| Self(x25519::StaticSecret::from(*bytes)))
    }

    /// La chiave da comunicare al server.
    #[must_use]
    pub fn public(&self) -> PublicKey {
        PublicKey(x25519::PublicKey::from(&self.0))
    }

    /// Falso se con la chiave dell'altro lato il segreto comune sarebbe prevedibile.
    pub(crate) fn agrees_with(&self, peer: &PublicKey) -> bool {
        self.0.diffie_hellman(&peer.0).was_contributory()
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::new(&*decode(text)?)
    }
}

impl fmt::Debug for PrivateKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PrivateKey(nascosta)")
    }
}

/// Chiave aggiuntiva, conosciuta solo dai due lati.
#[derive(Clone)]
pub struct PresharedKey(pub(crate) gotatun_noise::PresharedKey);

impl PresharedKey {
    /// Da 32 byte segreti. Una chiave di soli zeri per WireGuard significa «nessuna».
    #[must_use]
    pub fn new(bytes: &[u8; 32]) -> Option<Self> {
        (*bytes != [0; 32]).then(|| Self(gotatun_noise::PresharedKey::copy_from(bytes)))
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::new(&*decode(text)?)
    }
}

impl fmt::Debug for PresharedKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PresharedKey(nascosta)")
    }
}

/// Chiave pubblica: identifica il server e si può mostrare.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(pub(crate) x25519::PublicKey);

impl PublicKey {
    #[must_use]
    pub fn new(bytes: [u8; 32]) -> Self {
        Self(x25519::PublicKey::from(bytes))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_bytes()
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Some(Self::new(*decode(text)?))
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = [0; 44];
        let text = Base64::encode(self.as_bytes(), &mut text).map_err(|_| fmt::Error)?;
        formatter.write_str(text)
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "PublicKey({self})")
    }
}

/// `Base64` in tempo costante: la durata non dipende dal contenuto della chiave.
fn decode(text: &str) -> Option<Zeroizing<[u8; 32]>> {
    let mut bytes = Zeroizing::new([0; 32]);
    let length = Base64::decode(text, &mut *bytes).ok()?.len();
    (length == 32).then_some(bytes)
}
