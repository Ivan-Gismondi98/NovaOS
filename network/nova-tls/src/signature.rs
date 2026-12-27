//! Verifica delle firme dei certificati e di chi li presenta. Qui nulla è segreto.

use p256::ecdsa::signature::hazmat::PrehashVerifier;
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::{pkcs1v15, pss};
use rustls::SignatureScheme;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{
    AlgorithmIdentifier, InvalidSignature, SignatureVerificationAlgorithm, alg_id,
};
use sha2::{Digest, Sha256, Sha384, Sha512};

/// Bit della chiave RSA più corta accettata.
const MIN_RSA: usize = 2048;

type Verifier = fn(&[u8], &[u8], &[u8]) -> Option<()>;

/// Algoritmo della chiave e della firma, e funzione che riceve chiave, messaggio e firma.
#[derive(Debug)]
struct Algorithm {
    key: AlgorithmIdentifier,
    signature: AlgorithmIdentifier,
    verify: Verifier,
}

impl SignatureVerificationAlgorithm for Algorithm {
    fn verify_signature(
        &self,
        key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        (self.verify)(key, message, signature).ok_or(InvalidSignature)
    }

    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        self.key
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        self.signature
    }
}

fn p256<D: Digest>(key: &[u8], message: &[u8], signature: &[u8]) -> Option<()> {
    let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(key).ok()?;
    let signature = p256::ecdsa::Signature::from_der(signature).ok()?;
    key.verify_prehash(&D::digest(message), &signature).ok()
}

fn p384<D: Digest>(key: &[u8], message: &[u8], signature: &[u8]) -> Option<()> {
    let key = p384::ecdsa::VerifyingKey::from_sec1_bytes(key).ok()?;
    let signature = p384::ecdsa::Signature::from_der(signature).ok()?;
    key.verify_prehash(&D::digest(message), &signature).ok()
}

fn ed25519(key: &[u8], message: &[u8], signature: &[u8]) -> Option<()> {
    let key = ed25519_dalek::VerifyingKey::from_bytes(key.try_into().ok()?).ok()?;
    let signature = ed25519_dalek::Signature::from_slice(signature).ok()?;
    key.verify_strict(message, &signature).ok()
}

/// La libreria rifiuta da sé le chiavi oltre 8192 bit.
fn rsa_key(key: &[u8]) -> Option<rsa::PublicKey> {
    use rsa::traits::PublicKeyParts;
    let key = rsa::PublicKey::from_pkcs1_der(key).ok()?;
    (key.n().bit_width() as usize >= MIN_RSA).then_some(key)
}

macro_rules! rsa {
    ($pkcs1:ident, $pss:ident, $digest:ident) => {
        fn $pkcs1(key: &[u8], message: &[u8], signature: &[u8]) -> Option<()> {
            let key = pkcs1v15::VerifyingKey::<$digest>::new(rsa_key(key)?);
            let signature = pkcs1v15::Signature::try_from(signature).ok()?;
            key.verify_prehash(&$digest::digest(message), &signature)
                .ok()
        }

        fn $pss(key: &[u8], message: &[u8], signature: &[u8]) -> Option<()> {
            // Il sale è lungo quanto l'impronta: RFC 8446, cap. 4.2.3.
            let key = pss::VerifyingKey::<$digest>::new(rsa_key(key)?);
            let signature = pss::Signature::try_from(signature).ok()?;
            key.verify_prehash(&$digest::digest(message), &signature)
                .ok()
        }
    };
}

rsa!(pkcs1_sha256, pss_sha256, Sha256);
rsa!(pkcs1_sha384, pss_sha384, Sha384);
rsa!(pkcs1_sha512, pss_sha512, Sha512);

macro_rules! algorithms {
    ($($name:ident: $key:ident, $signature:ident, $verify:expr;)*) => {
        $(static $name: &dyn SignatureVerificationAlgorithm = &Algorithm {
            key: alg_id::$key,
            signature: alg_id::$signature,
            verify: $verify,
        };)*

        static ALL: &[&dyn SignatureVerificationAlgorithm] = &[$($name),*];
    };
}

algorithms! {
    P256_SHA256: ECDSA_P256, ECDSA_SHA256, p256::<Sha256>;
    P256_SHA384: ECDSA_P256, ECDSA_SHA384, p256::<Sha384>;
    P384_SHA256: ECDSA_P384, ECDSA_SHA256, p384::<Sha256>;
    P384_SHA384: ECDSA_P384, ECDSA_SHA384, p384::<Sha384>;
    ED25519: ED25519, ED25519, ed25519;
    PKCS1_SHA256: RSA_ENCRYPTION, RSA_PKCS1_SHA256, pkcs1_sha256;
    PKCS1_SHA384: RSA_ENCRYPTION, RSA_PKCS1_SHA384, pkcs1_sha384;
    PKCS1_SHA512: RSA_ENCRYPTION, RSA_PKCS1_SHA512, pkcs1_sha512;
    PSS_SHA256: RSA_ENCRYPTION, RSA_PSS_SHA256, pss_sha256;
    PSS_SHA384: RSA_ENCRYPTION, RSA_PSS_SHA384, pss_sha384;
    PSS_SHA512: RSA_ENCRYPTION, RSA_PSS_SHA512, pss_sha512;
}

/// Con PKCS#1 si accettano solo i certificati: chi si presenta deve usare PSS, RFC 8446, cap. 4.2.3.
pub(crate) static ALGORITHMS: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: ALL,
    mapping: &[
        // La prima di ogni gruppo è quella ammessa in TLS 1.3.
        (
            SignatureScheme::ECDSA_NISTP384_SHA384,
            &[P384_SHA384, P256_SHA384],
        ),
        (
            SignatureScheme::ECDSA_NISTP256_SHA256,
            &[P256_SHA256, P384_SHA256],
        ),
        (SignatureScheme::ED25519, &[ED25519]),
        (SignatureScheme::RSA_PSS_SHA512, &[PSS_SHA512]),
        (SignatureScheme::RSA_PSS_SHA384, &[PSS_SHA384]),
        (SignatureScheme::RSA_PSS_SHA256, &[PSS_SHA256]),
        (SignatureScheme::RSA_PKCS1_SHA512, &[PKCS1_SHA512]),
        (SignatureScheme::RSA_PKCS1_SHA384, &[PKCS1_SHA384]),
        (SignatureScheme::RSA_PKCS1_SHA256, &[PKCS1_SHA256]),
    ],
};

#[cfg(test)]
mod tests {
    use super::ALL;

    fn bytes(text: &str) -> Vec<u8> {
        let digits = text.as_bytes().chunks(2);
        digits
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    /// Le firme sono di OpenSSL: vedere network/nova-net-simulator, `certificates/generate.sh`.
    #[test]
    fn accepts_only_right_signatures() {
        const MESSAGE: &[u8] = b"Messaggio di prova";
        let names = [
            "P256_SHA256",
            "P256_SHA384",
            "P384_SHA256",
            "P384_SHA384",
            "ED25519",
            "PKCS1_SHA256",
            "PKCS1_SHA384",
            "PKCS1_SHA512",
            "PSS_SHA256",
            "PSS_SHA384",
            "PSS_SHA512",
        ];
        assert_eq!(names.len(), ALL.len());
        let lines: Vec<Vec<&str>> = include_str!("firme.txt")
            .lines()
            .map(|line| line.split(' ').collect())
            .collect();
        for (name, algorithm) in names.into_iter().zip(ALL) {
            for line in &lines {
                let (key, signature) = (bytes(line[1]), bytes(line[2]));
                let is_valid = |key: &[u8], message: &[u8], signature: &[u8]| {
                    algorithm.verify_signature(key, message, signature).is_ok()
                };
                // Ogni algoritmo accetta la propria firma e nessun'altra.
                assert_eq!(is_valid(&key, MESSAGE, &signature), line[0] == name);
                if line[0] != name {
                    continue;
                }
                assert!(!is_valid(&key, b"Messaggio diverso", &signature));
                assert!(!is_valid(&key[1..], MESSAGE, &signature));
                assert!(!is_valid(&[], MESSAGE, &signature));
                assert!(!is_valid(&key, MESSAGE, &[]));
                for index in [0, signature.len() / 2, signature.len() - 1] {
                    let mut altered = signature.clone();
                    altered[index] ^= 1;
                    assert!(!is_valid(&key, MESSAGE, &altered), "{name}, {index}");
                }
            }
        }
    }
}
