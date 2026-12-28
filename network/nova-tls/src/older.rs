//! Cifratura dei messaggi di TLS 1.2, solo con gli algoritmi ancora sicuri: accordo nuovo per ogni connessione e messaggi
//! autenticati. La usa soltanto chi lo chiede con `Client::for_sites`.

use aes_gcm::{Aes128Gcm, Aes256Gcm};
use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{AeadInOut, KeyInit, Nonce, Tag};
use rustls::crypto::cipher::{
    AeadKey, InboundOpaqueMessage, InboundPlainMessage, Iv, KeyBlockShape, MessageDecrypter,
    MessageEncrypter, Nonce as MessageNonce, OutboundOpaqueMessage, OutboundPlainMessage,
    PrefixedPayload, Tls12AeadAlgorithm, UnsupportedOperationError, make_tls12_aad,
};
use rustls::crypto::tls12::PrfUsingHmac;
use rustls::crypto::{CipherSuiteCommon, KeyExchangeAlgorithm};
use rustls::{
    CipherSuite, ConnectionTrafficSecrets, Error, SignatureScheme, SupportedCipherSuite,
    Tls12CipherSuite,
};

use crate::cipher::{AES_LIMIT, TAG};
use crate::digest::{SHA256, SHA384};

/// Byte del testo in un messaggio: RFC 5246, cap. 6.2.1.
const MAX_TEXT: usize = 1 << 14;
/// Parte segreta del numero di un messaggio con AES: RFC 5288, cap. 3.
const SECRET: usize = 4;
/// Parte che viaggia con il messaggio.
const EXPLICIT: usize = 8;

const ECDSA: &[SignatureScheme] = &[
    SignatureScheme::ED25519,
    SignatureScheme::ECDSA_NISTP384_SHA384,
    SignatureScheme::ECDSA_NISTP256_SHA256,
];
const RSA: &[SignatureScheme] = &[
    SignatureScheme::RSA_PSS_SHA512,
    SignatureScheme::RSA_PSS_SHA384,
    SignatureScheme::RSA_PSS_SHA256,
    SignatureScheme::RSA_PKCS1_SHA512,
    SignatureScheme::RSA_PKCS1_SHA384,
    SignatureScheme::RSA_PKCS1_SHA256,
];

macro_rules! suites {
    ($($name:ident: $suite:ident, $hash:ident, $limit:expr, $sign:ident, $algorithm:ty;)*) => {
        $(static $name: Tls12CipherSuite = Tls12CipherSuite {
            common: CipherSuiteCommon {
                suite: CipherSuite::$suite,
                hash_provider: &$hash,
                confidentiality_limit: $limit,
            },
            prf_provider: &PrfUsingHmac(&$hash),
            kx: KeyExchangeAlgorithm::ECDHE,
            sign: $sign,
            aead_alg: &Algorithm::<$algorithm>(std::marker::PhantomData),
        };)*

        const ALL: &[SupportedCipherSuite] = &[$(SupportedCipherSuite::Tls12(&$name)),*];
    };
}

suites! {
    ECDSA_AES_256: TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384, SHA384, AES_LIMIT, ECDSA, Aes256Gcm;
    RSA_AES_256: TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384, SHA384, AES_LIMIT, RSA, Aes256Gcm;
    ECDSA_AES_128: TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256, SHA256, AES_LIMIT, ECDSA, Aes128Gcm;
    RSA_AES_128: TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, SHA256, AES_LIMIT, RSA, Aes128Gcm;
    ECDSA_CHACHA: TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256, SHA256, u64::MAX, ECDSA, ChaCha20Poly1305;
    RSA_CHACHA: TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256, SHA256, u64::MAX, RSA, ChaCha20Poly1305;
}

/// In ordine di preferenza, come per TLS 1.3.
pub(crate) fn suites() -> Vec<SupportedCipherSuite> {
    let mut suites = ALL.to_vec();
    if !std::arch::is_x86_feature_detected!("aes") {
        suites.rotate_right(2);
    }
    suites
}

struct Algorithm<A>(std::marker::PhantomData<fn() -> A>);

/// Come si forma il numero di ogni messaggio.
trait Numbered {
    const SHAPE: KeyBlockShape;
}

macro_rules! aes {
    ($($algorithm:ty: $length:expr;)*) => {
        $(impl Numbered for $algorithm {
            const SHAPE: KeyBlockShape = KeyBlockShape {
                enc_key_len: $length,
                fixed_iv_len: SECRET,
                explicit_nonce_len: EXPLICIT,
            };
        })*
    };
}

aes! {
    Aes128Gcm: 16;
    Aes256Gcm: 32;
}

impl Numbered for ChaCha20Poly1305 {
    const SHAPE: KeyBlockShape = KeyBlockShape {
        enc_key_len: 32,
        fixed_iv_len: 12,
        explicit_nonce_len: 0,
    };
}

struct Cipher<A> {
    algorithm: A,
    /// Per ricevere con AES conta solo la parte segreta.
    iv: Iv,
    /// Byte del numero che viaggiano con il messaggio.
    explicit: usize,
}

impl<A: AeadInOut + KeyInit + Numbered + Send + Sync + 'static> Algorithm<A> {
    #[expect(
        clippy::expect_used,
        reason = "rustls usa le lunghezze di key_block_shape"
    )]
    fn cipher(key: &AeadKey, parts: [&[u8]; 2]) -> Box<Cipher<A>> {
        let mut iv = [0; SECRET + EXPLICIT];
        let (secret, explicit) = iv.split_at_mut(parts[0].len());
        secret.copy_from_slice(parts[0]);
        explicit[..parts[1].len()].copy_from_slice(parts[1]);
        Box::new(Cipher {
            algorithm: A::new_from_slice(key.as_ref()).expect("chiave della lunghezza giusta"),
            iv: Iv::new(iv),
            explicit: A::SHAPE.explicit_nonce_len,
        })
    }
}

impl<A: AeadInOut + KeyInit + Numbered + Send + Sync + 'static> Tls12AeadAlgorithm
    for Algorithm<A>
{
    fn encrypter(&self, key: AeadKey, iv: &[u8], extra: &[u8]) -> Box<dyn MessageEncrypter> {
        Self::cipher(&key, [iv, extra])
    }

    fn decrypter(&self, key: AeadKey, iv: &[u8]) -> Box<dyn MessageDecrypter> {
        Self::cipher(&key, [iv, &[]])
    }

    fn key_block_shape(&self) -> KeyBlockShape {
        A::SHAPE
    }

    /// Le chiavi non escono da qui.
    fn extract_keys(
        &self,
        _: AeadKey,
        _: &[u8],
        _: &[u8],
    ) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Err(UnsupportedOperationError)
    }
}

impl<A: AeadInOut + Send + Sync> MessageEncrypter for Cipher<A> {
    fn encrypt(
        &mut self,
        message: OutboundPlainMessage<'_>,
        sequence: u64,
    ) -> Result<OutboundOpaqueMessage, Error> {
        let length = message.payload.len();
        let mut payload = PrefixedPayload::with_capacity(self.encrypted_payload_len(length));
        // Mai ripetuto con la stessa chiave: contiene il numero del messaggio.
        let number = MessageNonce::new(&self.iv, sequence).0;
        payload.extend_from_slice(&number[number.len() - self.explicit..]);
        payload.extend_from_chunks(&message.payload);
        let nonce = Nonce::<A>::try_from(&number[..]).map_err(|_| Error::EncryptError)?;
        let associated = make_tls12_aad(sequence, message.typ, message.version, length);
        let text = &mut payload.as_mut()[self.explicit..];
        let tag = self
            .algorithm
            .encrypt_inout_detached(&nonce, &associated, text.into())
            .map_err(|_| Error::EncryptError)?;
        payload.extend_from_slice(&tag);
        Ok(OutboundOpaqueMessage::new(
            message.typ,
            message.version,
            payload,
        ))
    }

    fn encrypted_payload_len(&self, length: usize) -> usize {
        self.explicit + length + TAG
    }
}

impl<A: AeadInOut + Send + Sync> MessageDecrypter for Cipher<A> {
    fn decrypt<'a>(
        &mut self,
        mut message: InboundOpaqueMessage<'a>,
        sequence: u64,
    ) -> Result<InboundPlainMessage<'a>, Error> {
        let payload = &mut message.payload;
        let length = payload
            .len()
            .checked_sub(self.explicit + TAG)
            .ok_or(Error::DecryptError)?;
        // Con AES il numero lo sceglie chi invia, ma quello del messaggio resta tra i dati autenticati.
        let mut number = MessageNonce::new(&self.iv, sequence).0;
        if self.explicit > 0 {
            number = MessageNonce::new(&self.iv, 0).0;
            number[SECRET..].copy_from_slice(&payload[..self.explicit]);
        }
        let nonce = Nonce::<A>::try_from(&number[..]).map_err(|_| Error::DecryptError)?;
        let associated = make_tls12_aad(sequence, message.typ, message.version, length);
        let (text, tag) = payload[self.explicit..].split_at_mut(length);
        let tag = Tag::<A>::try_from(&*tag).map_err(|_| Error::DecryptError)?;
        self.algorithm
            .decrypt_inout_detached(&nonce, &associated, text.into(), &tag)
            .map_err(|_| Error::DecryptError)?;
        if length > MAX_TEXT {
            return Err(Error::PeerSentOversizedRecord);
        }
        payload.copy_within(self.explicit..self.explicit + length, 0);
        payload.truncate(length);
        Ok(message.into_plain_message())
    }
}
