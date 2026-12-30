//! Cifratura dei messaggi di TLS 1.3.

use aes_gcm::{Aes128Gcm, Aes256Gcm};
use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{AeadInOut, KeyInit, Nonce, Tag};
use rustls::crypto::CipherSuiteCommon;
use rustls::crypto::cipher::{
    AeadKey, InboundOpaqueMessage, InboundPlainMessage, Iv, MessageDecrypter, MessageEncrypter,
    Nonce as MessageNonce, OutboundOpaqueMessage, OutboundPlainMessage, PrefixedPayload,
    Tls13AeadAlgorithm, UnsupportedOperationError, make_tls13_aad,
};
use rustls::crypto::tls13::HkdfUsingHmac;
use rustls::{
    CipherSuite, ConnectionTrafficSecrets, ContentType, Error, ProtocolVersion,
    SupportedCipherSuite, Tls13CipherSuite,
};

use crate::digest::{SHA256, SHA384};

/// Byte che autenticano un messaggio, uguali per i tre algoritmi.
pub(crate) const TAG: usize = 16;

/// Messaggi cifrati con la stessa chiave prima di cambiarla: limite di AES-GCM nella RFC 8446, cap. 5.5, che per
/// messaggi interi è 2^24,5.
pub(crate) const AES_LIMIT: u64 = 1 << 24;

/// In ordine di preferenza. AES è più veloce di `ChaCha20` se il processore ha istruzioni proprie; senza, in
/// software resta a tempo costante ma è lento.
pub(crate) fn suites() -> [SupportedCipherSuite; 3] {
    let [aes_256, aes_128, chacha] = [
        SupportedCipherSuite::Tls13(&AES_256),
        SupportedCipherSuite::Tls13(&AES_128),
        SupportedCipherSuite::Tls13(&CHACHA),
    ];
    if has_fast_aes() {
        [aes_256, aes_128, chacha]
    } else {
        [chacha, aes_256, aes_128]
    }
}

/// Vero se il processore ha istruzioni proprie per AES. Su ARM64 un programma non lo può sapere: solo il kernel legge i
/// registri che le dichiarano.
pub(crate) fn has_fast_aes() -> bool {
    #[cfg(target_arch = "x86_64")]
    return std::arch::is_x86_feature_detected!("aes");
    #[cfg(not(target_arch = "x86_64"))]
    false
}

static CHACHA: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_CHACHA20_POLY1305_SHA256,
        hash_provider: &SHA256,
        confidentiality_limit: u64::MAX,
    },
    hkdf_provider: &HkdfUsingHmac(&SHA256),
    aead_alg: &Algorithm::<ChaCha20Poly1305>(std::marker::PhantomData),
    quic: None,
};

static AES_256: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_AES_256_GCM_SHA384,
        hash_provider: &SHA384,
        confidentiality_limit: AES_LIMIT,
    },
    hkdf_provider: &HkdfUsingHmac(&SHA384),
    aead_alg: &Algorithm::<Aes256Gcm>(std::marker::PhantomData),
    quic: None,
};

static AES_128: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_AES_128_GCM_SHA256,
        hash_provider: &SHA256,
        confidentiality_limit: AES_LIMIT,
    },
    hkdf_provider: &HkdfUsingHmac(&SHA256),
    aead_alg: &Algorithm::<Aes128Gcm>(std::marker::PhantomData),
    quic: None,
};

struct Algorithm<A>(std::marker::PhantomData<fn() -> A>);

impl<A: AeadInOut + KeyInit + Send + Sync + 'static> Algorithm<A> {
    #[expect(
        clippy::expect_used,
        reason = "rustls usa la lunghezza indicata da key_len"
    )]
    fn cipher(key: &AeadKey, iv: Iv) -> Box<Cipher<A>> {
        let algorithm = A::new_from_slice(key.as_ref()).expect("chiave della lunghezza giusta");
        Box::new(Cipher { algorithm, iv })
    }
}

impl<A: AeadInOut + KeyInit + Send + Sync + 'static> Tls13AeadAlgorithm for Algorithm<A> {
    fn encrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageEncrypter> {
        Self::cipher(&key, iv)
    }

    fn decrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageDecrypter> {
        Self::cipher(&key, iv)
    }

    fn key_len(&self) -> usize {
        A::key_size()
    }

    /// Le chiavi non escono da qui.
    fn extract_keys(
        &self,
        _: AeadKey,
        _: Iv,
    ) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Err(UnsupportedOperationError)
    }
}

struct Cipher<A> {
    algorithm: A,
    iv: Iv,
}

impl<A: AeadInOut> Cipher<A> {
    fn nonce(&self, sequence: u64) -> Result<Nonce<A>, Error> {
        let nonce = MessageNonce::new(&self.iv, sequence).0;
        Nonce::<A>::try_from(&nonce[..]).map_err(|_| Error::EncryptError)
    }
}

impl<A: AeadInOut + Send + Sync> MessageEncrypter for Cipher<A> {
    fn encrypt(
        &mut self,
        message: OutboundPlainMessage<'_>,
        sequence: u64,
    ) -> Result<OutboundOpaqueMessage, Error> {
        let length = self.encrypted_payload_len(message.payload.len());
        let mut payload = PrefixedPayload::with_capacity(length);
        payload.extend_from_chunks(&message.payload);
        payload.extend_from_slice(&message.typ.to_array());
        let nonce = self.nonce(sequence)?;
        let tag = self
            .algorithm
            .encrypt_inout_detached(&nonce, &make_tls13_aad(length), payload.as_mut().into())
            .map_err(|_| Error::EncryptError)?;
        payload.extend_from_slice(&tag);
        // Per i dispositivi intermedi ogni messaggio cifrato sembra un dato di TLS 1.2: RFC 8446, cap. 5.2.
        Ok(OutboundOpaqueMessage::new(
            ContentType::ApplicationData,
            ProtocolVersion::TLSv1_2,
            payload,
        ))
    }

    fn encrypted_payload_len(&self, length: usize) -> usize {
        // Segue anche il tipo del messaggio, che resta nascosto.
        length + 1 + TAG
    }
}

impl<A: AeadInOut + Send + Sync> MessageDecrypter for Cipher<A> {
    fn decrypt<'a>(
        &mut self,
        mut message: InboundOpaqueMessage<'a>,
        sequence: u64,
    ) -> Result<InboundPlainMessage<'a>, Error> {
        let payload = &mut message.payload;
        let associated = make_tls13_aad(payload.len());
        let length = payload.len().checked_sub(TAG).ok_or(Error::DecryptError)?;
        let nonce = self.nonce(sequence)?;
        let (data, tag) = payload.split_at_mut(length);
        let tag = Tag::<A>::try_from(&*tag).map_err(|_| Error::DecryptError)?;
        self.algorithm
            .decrypt_inout_detached(&nonce, &associated, data.into(), &tag)
            .map_err(|_| Error::DecryptError)?;
        payload.truncate(length);
        message.into_tls13_unpadded_message()
    }
}
