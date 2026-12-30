# Componenti delle connessioni cifrate

Librerie usate da `network/nova-tls`, oltre a quelle già elencate nell'[inventario](README.md). Arrivano da crates.io, senza modifiche. Verificato il 27 dicembre 2026; `hpke` e `zeroize_derive`, per il nome del sito nascosto, il 30 dicembre 2026.

Tutte le licenze sono permissive. Chi distribuisce un programma che le usa deve includerne i testi. Per `webpki-roots`, l'elenco delle autorità di Mozilla, va incluso il testo della CDLA-Permissive-2.0.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `aes` | 0.9.4 | MIT OR Apache-2.0 | https://github.com/RustCrypto/block-ciphers | Collegato |
| `aes-gcm` | 0.11.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs | Collegato |
| `autocfg` | 1.5.2 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg | Solo compilazione |
| `base16ct` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `const-oid` | 0.10.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `cpubits` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils | Collegato |
| `crypto-bigint` | 0.7.12 | Apache-2.0 OR MIT | https://github.com/RustCrypto/crypto-bigint | Collegato |
| `crypto-primes` | 0.7.2 | Apache-2.0 OR MIT | https://github.com/entropyxyz/crypto-primes | Collegato |
| `ctr` | 0.10.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/block-modes | Collegato |
| `der` | 0.8.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `ecdsa` | 0.17.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures | Collegato |
| `elliptic-curve` | 0.14.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/traits | Collegato |
| `ff` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/zkcrypto/ff | Collegato |
| `ghash` | 0.6.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes | Collegato |
| `group` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/zkcrypto/group | Collegato |
| `hkdf` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/KDFs | Collegato |
| `hmac` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/MACs | Collegato |
| `hpke` | 0.15.3 | MIT OR Apache-2.0 | https://github.com/rozbb/rust-hpke | Collegato |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits | Collegato |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell | Collegato |
| `p256` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves | Collegato |
| `p384` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves | Collegato |
| `pem-rfc7468` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `pkcs1` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `pkcs8` | 0.11.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `polyval` | 0.7.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes | Collegato |
| `primefield` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves | Collegato |
| `primeorder` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves | Collegato |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 | https://github.com/rust-random/rand_core | Collegato |
| `rfc6979` | 0.6.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures | Collegato |
| `rsa` | 0.10.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/RSA | Collegato |
| `rustls` | 0.23.49 | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls | Collegato |
| `rustls-pki-types` | 1.16.0 | MIT OR Apache-2.0 | https://github.com/rustls/pki-types | Collegato |
| `rustls-webpki` | 0.103.17 | ISC | https://github.com/rustls/webpki | Collegato |
| `sec1` | 0.8.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `spki` | 0.8.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato |
| `untrusted` | 0.9.0 | ISC | https://github.com/briansmith/untrusted | Collegato |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 | https://github.com/rustls/webpki-roots | Collegato |
| `wnaf` | 0.14.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves | Collegato |
| `x25519-dalek` | 3.0.0 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek | Collegato |
| `zeroize_derive` | 1.5.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils | Solo compilazione |

`Cargo.lock` contiene anche `ring`, `getrandom`, `serde` e altri componenti facoltativi: non vengono compilati, e `nova-tls` non contiene codice C.

Il 27 dicembre 2026 nessun avviso di sicurezza noto riguarda le versioni usate. `rsa` ha avuto un difetto sulle chiavi private, corretto dalla 0.10.0 (RUSTSEC-2023-0071); qui verifica soltanto firme. `rustls-webpki` ne ha avuti nel 2026, corretti dalla 0.103.13.
