//! Impronte e codici di autenticazione, con SHA-256 e SHA-384.

use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use rustls::crypto::hash::{Context, Hash, HashAlgorithm, Output};
use rustls::crypto::hmac::{self as tls_hmac, Key, Tag};
use sha2::{Digest, Sha256, Sha384};

macro_rules! digest {
    ($digest:ident, $algorithm:expr) => {
        impl Hash for Provider<$digest> {
            fn start(&self) -> Box<dyn Context> {
                Box::new(Running($digest::new()))
            }

            fn hash(&self, data: &[u8]) -> Output {
                Output::new(&$digest::digest(data))
            }

            fn output_len(&self) -> usize {
                <$digest as Digest>::output_size()
            }

            fn algorithm(&self) -> HashAlgorithm {
                $algorithm
            }
        }

        impl Context for Running<$digest> {
            fn fork_finish(&self) -> Output {
                Output::new(&self.0.clone().finalize())
            }

            fn fork(&self) -> Box<dyn Context> {
                Box::new(Self(self.0.clone()))
            }

            fn finish(self: Box<Self>) -> Output {
                Output::new(&self.0.finalize())
            }

            fn update(&mut self, data: &[u8]) {
                self.0.update(data);
            }
        }

        impl tls_hmac::Hmac for Provider<$digest> {
            fn with_key(&self, key: &[u8]) -> Box<dyn Key> {
                // HMAC accetta chiavi di qualsiasi lunghezza.
                let key = Hmac::<$digest>::new_from_slice(key).expect("chiave accettata");
                Box::new(Running(key))
            }

            fn hash_output_len(&self) -> usize {
                <$digest as Digest>::output_size()
            }
        }

        impl Key for Running<Hmac<$digest>> {
            fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> Tag {
                let mut code = self.0.clone();
                code.update(first);
                for part in middle {
                    code.update(part);
                }
                code.update(last);
                Tag::new(&code.finalize().into_bytes())
            }

            fn tag_len(&self) -> usize {
                <$digest as Digest>::output_size()
            }
        }
    };
}

/// Sia impronta sia codice di autenticazione, secondo il tratto con cui viene usato.
pub(crate) struct Provider<D>(std::marker::PhantomData<fn() -> D>);

struct Running<T>(T);

pub(crate) static SHA256: Provider<Sha256> = Provider(std::marker::PhantomData);
pub(crate) static SHA384: Provider<Sha384> = Provider(std::marker::PhantomData);

digest!(Sha256, HashAlgorithm::SHA256);
digest!(Sha384, HashAlgorithm::SHA384);
