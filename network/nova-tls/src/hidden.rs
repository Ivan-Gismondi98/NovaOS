//! Nome del server nascosto a chi osserva la rete: Encrypted Client Hello, RFC 9849.
//!
//! Il sito pubblica le proprie chiavi tra i nomi di Internet. Il vero saluto viaggia cifrato con una di queste, dentro un
//! altro che indica solo il nome di chi ospita il sito. Il protocollo è di `rustls`, la cifratura della libreria `hpke`
//! (RFC 9180): qui c'è il collegamento tra le due.

use std::convert::Infallible;
use std::fmt;
use std::io;
use std::marker::PhantomData;

use hpke::aead::{Aead, AeadCtxR, AeadCtxS, AesGcm128, AesGcm256, ChaCha20Poly1305};
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::rand_core::{TryCryptoRng, TryRng};
use hpke::{
    Deserializable, Kem, OpModeR, OpModeS, Serializable, setup_receiver, setup_sender_with_rng,
};
use rustls::client::{EchConfig, EchMode};
use rustls::crypto::hpke::{
    EncapsulatedSecret, Hpke, HpkeOpener, HpkePrivateKey, HpkePublicKey, HpkeSealer, HpkeSuite,
};
use rustls::internal::msgs::codec::Codec;
use rustls::internal::msgs::enums::{HpkeAead, HpkeKdf, HpkeKem};
use rustls::internal::msgs::handshake::{EchConfigPayload, HpkeSymmetricCipherSuite};
use rustls::pki_types::EchConfigListBytes;
use rustls::{Error, PeerIncompatible};

use crate::random;

type Key = <X25519HkdfSha256 as Kem>::PublicKey;
type Secret = <X25519HkdfSha256 as Kem>::PrivateKey;
type Encapsulated = <X25519HkdfSha256 as Kem>::EncappedKey;

const WRONG: Error = Error::EncryptError;

/// Le chiavi con cui un sito fa nascondere il proprio nome.
#[derive(Clone, Debug)]
pub struct HiddenName(EchConfig);

impl HiddenName {
    /// Legge l'elenco pubblicato dal sito, il valore `ech` di un record HTTPS. `None` se non contiene una chiave che si sa
    /// usare.
    #[must_use]
    pub fn read(list: &[u8]) -> Option<Self> {
        let list = EchConfigListBytes::from(list);
        EchConfig::new(list, SUITES).ok().map(Self)
    }

    pub(crate) fn mode(&self) -> EchMode {
        EchMode::Enable(self.0.clone())
    }
}

/// Il server non ha riconosciuto le chiavi, e lo ha dimostrato con il certificato di chi ospita il sito: nessun altro può
/// farlo credere. Il nome del sito non è uscito.
#[derive(Clone, Debug)]
pub enum Rejection {
    /// Le chiavi da usare sono altre: quelle conosciute erano vecchie.
    Others(HiddenName),
    /// Il server non nasconde più i nomi, o lo fa in un modo che non si conosce.
    Unsupported,
}

impl Rejection {
    /// Il rifiuto dentro un errore di questo modulo. `None` se l'errore è un altro.
    #[must_use]
    pub fn of(error: &io::Error) -> Option<Self> {
        let error = error.get_ref()?.downcast_ref::<Error>()?;
        let Error::PeerIncompatible(PeerIncompatible::ServerRejectedEncryptedClientHello(others)) =
            error
        else {
            return None;
        };
        let others = others
            .as_ref()
            .and_then(|others| HiddenName::read(&encode(others)));
        Some(others.map_or(Self::Unsupported, Self::Others))
    }
}

/// L'elenco come viaggia, preceduto dalla lunghezza.
fn encode(keys: &[EchConfigPayload]) -> Vec<u8> {
    let mut list = vec![0; 2];
    for key in keys {
        key.encode(&mut list);
    }
    // Arriva da un messaggio che ha già questo limite.
    let length = (list.len() - 2) as u16;
    list[..2].copy_from_slice(&length.to_be_bytes());
    list
}

/// Cifrature con cui si nasconde un nome, anche per il server delle prove.
#[must_use]
pub fn hiding_suites() -> &'static [&'static dyn Hpke] {
    SUITES
}

/// L'ordine lo sceglie il sito.
static SUITES: &[&dyn Hpke] = &[
    &Suite::<AesGcm128>(PhantomData),
    &Suite::<AesGcm256>(PhantomData),
    &Suite::<ChaCha20Poly1305>(PhantomData),
];

struct Suite<A>(PhantomData<fn() -> A>);

impl<A> fmt::Debug for Suite<A> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Suite")
    }
}

/// I numeri casuali del sistema. `hpke` non ammette che manchino: chi li chiede controlla dopo.
#[derive(Default)]
struct Source {
    has_failed: bool,
}

impl TryRng for Source {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        let mut bytes = [0; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut bytes = [0; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, target: &mut [u8]) -> Result<(), Infallible> {
        self.has_failed |= random(target).is_err();
        Ok(())
    }
}

impl TryCryptoRng for Source {}

struct Sealer<A: Aead>(AeadCtxS<A, HkdfSha256, X25519HkdfSha256>);

struct Opener<A: Aead>(AeadCtxR<A, HkdfSha256, X25519HkdfSha256>);

impl<A: Aead> fmt::Debug for Sealer<A> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Sealer")
    }
}

impl<A: Aead> fmt::Debug for Opener<A> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Opener")
    }
}

impl<A: Aead + 'static> HpkeSealer for Sealer<A>
where
    Self: Send + Sync,
{
    fn seal(&mut self, associated: &[u8], text: &[u8]) -> Result<Vec<u8>, Error> {
        self.0.seal(text, associated).map_err(|_| WRONG)
    }
}

impl<A: Aead + 'static> HpkeOpener for Opener<A>
where
    Self: Send + Sync,
{
    fn open(&mut self, associated: &[u8], data: &[u8]) -> Result<Vec<u8>, Error> {
        self.0
            .open(data, associated)
            .map_err(|_| Error::DecryptError)
    }
}

impl<A: Aead + 'static> Suite<A> {
    fn sealer(info: &[u8], key: &HpkePublicKey) -> Result<(EncapsulatedSecret, Sealer<A>), Error> {
        let key = Key::from_bytes(&key.0).map_err(|_| WRONG)?;
        let mut source = Source::default();
        let result = setup_sender_with_rng(&OpModeS::Base, &key, info, &mut source);
        let (secret, context): (Encapsulated, _) = result.map_err(|_| WRONG)?;
        if source.has_failed {
            return Err(Error::FailedToGetRandomBytes);
        }
        let secret = EncapsulatedSecret(secret.to_bytes().to_vec());
        Ok((secret, Sealer(context)))
    }

    fn opener(
        secret: &EncapsulatedSecret,
        info: &[u8],
        key: &HpkePrivateKey,
    ) -> Result<Opener<A>, Error> {
        let secret = Encapsulated::from_bytes(&secret.0).map_err(|_| Error::DecryptError)?;
        let key = Secret::from_bytes(key.secret_bytes()).map_err(|_| Error::DecryptError)?;
        let context = setup_receiver(&OpModeR::Base, &key, &secret, info);
        context.map(Opener).map_err(|_| Error::DecryptError)
    }
}

impl<A: Aead + 'static> Hpke for Suite<A>
where
    Sealer<A>: Send + Sync,
    Opener<A>: Send + Sync,
{
    fn seal(
        &self,
        info: &[u8],
        associated: &[u8],
        text: &[u8],
        key: &HpkePublicKey,
    ) -> Result<(EncapsulatedSecret, Vec<u8>), Error> {
        let (secret, mut sealer) = Self::sealer(info, key)?;
        Ok((secret, sealer.seal(associated, text)?))
    }

    fn setup_sealer(
        &self,
        info: &[u8],
        key: &HpkePublicKey,
    ) -> Result<(EncapsulatedSecret, Box<dyn HpkeSealer + 'static>), Error> {
        let (secret, sealer) = Self::sealer(info, key)?;
        Ok((secret, Box::new(sealer)))
    }

    fn open(
        &self,
        secret: &EncapsulatedSecret,
        info: &[u8],
        associated: &[u8],
        data: &[u8],
        key: &HpkePrivateKey,
    ) -> Result<Vec<u8>, Error> {
        Self::opener(secret, info, key)?.open(associated, data)
    }

    fn setup_opener(
        &self,
        secret: &EncapsulatedSecret,
        info: &[u8],
        key: &HpkePrivateKey,
    ) -> Result<Box<dyn HpkeOpener + 'static>, Error> {
        Ok(Box::new(Self::opener(secret, info, key)?))
    }

    fn generate_key_pair(&self) -> Result<(HpkePublicKey, HpkePrivateKey), Error> {
        let mut source = Source::default();
        let (secret, key) = X25519HkdfSha256::gen_keypair_with_rng(&mut source);
        if source.has_failed {
            return Err(Error::FailedToGetRandomBytes);
        }
        let key = HpkePublicKey(key.to_bytes().to_vec());
        Ok((key, HpkePrivateKey::from(secret.to_bytes().to_vec())))
    }

    fn suite(&self) -> HpkeSuite {
        HpkeSuite {
            kem: HpkeKem::DHKEM_X25519_HKDF_SHA256,
            sym: HpkeSymmetricCipherSuite {
                kdf_id: HpkeKdf::HKDF_SHA256,
                aead_id: HpkeAead::from(A::AEAD_ID),
            },
        }
    }
}
