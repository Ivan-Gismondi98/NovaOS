# Librerie della grafica

Generato da `scripts/design/licenze_prototipo.py`: non modificare a mano.

Servono a `graphics/prototype`, che gira su Linux e nelle prove e non viene distribuito. Quelle con "sì" fanno parte anche di `nova-graphics-server`, il servizio grafico di NOVA OS. La licenza è quella dichiarata da ogni pacchetto su crates.io; il testo nei sorgenti va verificato prima di adottare una libreria.

| Componente | Versione | Licenza (SPDX) | Nel servizio grafico | Fonte |
|---|---|---|---|---|
| `adler2` | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |  | https://github.com/oyvindln/adler2 |
| `aead` | 0.6.1 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/traits |
| `aes` | 0.9.4 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/block-ciphers |
| `aes-gcm` | 0.11.1 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/AEADs |
| `aes-siv` | 0.8.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/AEADs |
| `arrayref` | 0.3.9 | BSD-2-Clause |  | https://github.com/droundy/arrayref |
| `arrayvec` | 0.7.9 | MIT OR Apache-2.0 | sì | https://github.com/bluss/arrayvec |
| `autocfg` | 1.5.2 | Apache-2.0 OR MIT |  | https://github.com/cuviper/autocfg |
| `base16ct` | 1.0.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `base64ct` | 1.8.3 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `bitfield-struct` | 0.12.1 | MIT |  | https://github.com/wrenger/bitfield-struct-rs.git |
| `bitflags` | 1.3.2 | MIT OR Apache-2.0 |  | https://github.com/bitflags/bitflags |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | sì | https://github.com/bitflags/bitflags |
| `blake2` | 0.11.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/hashes |
| `block-buffer` | 0.12.3 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/utils |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT | sì | https://github.com/Lokathor/bytemuck |
| `bytemuck_derive` | 1.12.1 | Zlib OR Apache-2.0 OR MIT | sì | https://github.com/Lokathor/bytemuck |
| `byteorder` | 1.5.1 | Unlicense OR MIT |  | https://github.com/BurntSushi/byteorder |
| `bytes` | 1.12.2 | MIT |  | https://github.com/tokio-rs/bytes |
| `cc` | 1.16.0 | MIT OR Apache-2.0 |  | https://github.com/rust-lang/cc-rs |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 |  | https://github.com/rust-lang/cfg-if |
| `cfg_aliases` | 0.2.2 | MIT |  | https://github.com/katharostech/cfg_aliases |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/stream-ciphers |
| `chacha20poly1305` | 0.11.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/AEADs |
| `cipher` | 0.5.3 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/traits |
| `cmac` | 0.8.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/MACs |
| `cmov` | 0.5.4 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/utils |
| `color` | 0.3.3 | Apache-2.0 OR MIT | sì | https://github.com/linebender/color |
| `const-oid` | 0.10.3 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `constant_time_eq` | 0.4.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |  | https://github.com/cesarb/constant_time_eq |
| `core_maths` | 0.1.1 | MIT | sì | https://github.com/robertbastian/core_maths |
| `cosmic-text` | 0.19.0 | MIT OR Apache-2.0 |  | https://github.com/pop-os/cosmic-text |
| `cpubits` | 0.1.1 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/utils |
| `cpufeatures` | 0.3.2 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/utils |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 |  | https://github.com/srijs/rust-crc32fast |
| `crypto-bigint` | 0.7.12 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/crypto-bigint |
| `crypto-common` | 0.2.2 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/traits |
| `crypto-primes` | 0.7.2 | Apache-2.0 OR MIT |  | https://github.com/entropyxyz/crypto-primes |
| `ctr` | 0.10.1 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/block-modes |
| `ctutils` | 0.4.9 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/utils |
| `curve25519-dalek` | 5.1.0 | BSD-3-Clause |  | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/curve25519-dalek |
| `curve25519-dalek-derive` | 0.1.1 | MIT OR Apache-2.0 |  | https://github.com/dalek-cryptography/curve25519-dalek |
| `data-url` | 0.3.2 | MIT OR Apache-2.0 |  | https://github.com/servo/rust-url |
| `dbl` | 0.5.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/utils |
| `defmt` | 1.2.0 | MIT OR Apache-2.0 |  | https://github.com/knurling-rs/defmt |
| `defmt-macros` | 1.2.0 | MIT OR Apache-2.0 |  | https://github.com/knurling-rs/defmt |
| `defmt-parser` | 1.1.0 | MIT OR Apache-2.0 |  | https://github.com/knurling-rs/defmt |
| `der` | 0.8.3 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `digest` | 0.11.3 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/traits |
| `displaydoc` | 0.2.7 | MIT OR Apache-2.0 | sì | https://github.com/yaahc/displaydoc |
| `dlmalloc` | 0.2.14 | MIT OR Apache-2.0 |  | https://github.com/alexcrichton/dlmalloc-rs |
| `duplicate` | 2.0.1 | MIT OR Apache-2.0 |  | https://github.com/Emoun/duplicate |
| `ecdsa` | 0.17.1 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/signatures |
| `ed25519` | 3.0.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/signatures |
| `ed25519-dalek` | 3.0.0 | BSD-3-Clause |  | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/ed25519-dalek |
| `either` | 1.19.0 | MIT OR Apache-2.0 |  | https://github.com/rayon-rs/either |
| `elliptic-curve` | 0.14.3 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/traits |
| `etagere` | 0.3.1 | MIT OR Apache-2.0 | sì | https://github.com/nical/etagere |
| `euclid` | 0.22.14 | MIT OR Apache-2.0 | sì | https://github.com/servo/euclid |
| `eyre` | 0.6.14 | MIT OR Apache-2.0 |  | https://github.com/eyre-rs/eyre |
| `fdeflate` | 0.3.7 | MIT OR Apache-2.0 |  | https://github.com/image-rs/fdeflate |
| `fearless_simd` | 1.4.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/fearless_simd |
| `fearless_simd_macros` | 0.1.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/fearless_simd |
| `ff` | 0.14.0 | MIT OR Apache-2.0 |  | https://github.com/zkcrypto/ff |
| `fiat-crypto` | 0.3.0 | MIT OR Apache-2.0 OR BSD-1-Clause |  | https://github.com/mit-plv/fiat-crypto |
| `filtra` | 0.1.1 | Apache-2.0 OR MIT |  | https://github.com/LaurenzV/filtra |
| `filtra_core` | 0.1.1 | Apache-2.0 OR MIT |  | https://github.com/LaurenzV/filtra |
| `filtra_kernels` | 0.1.1 | Apache-2.0 OR MIT |  | https://github.com/LaurenzV/filtra |
| `filtra_types` | 0.1.1 | Apache-2.0 OR MIT |  | https://github.com/LaurenzV/filtra |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 |  | https://github.com/rust-lang/cc-rs |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 |  | https://github.com/rust-lang/flate2-rs |
| `float-cmp` | 0.9.0 | MIT |  | https://github.com/mikedilger/float-cmp |
| `foldhash` | 0.2.0 | Zlib | sì | https://github.com/orlp/foldhash |
| `font-types` | 0.11.3 | MIT OR Apache-2.0 |  | https://github.com/googlefonts/fontations |
| `font-types` | 0.12.7 | MIT OR Apache-2.0 | sì | https://github.com/googlefonts/fontations |
| `fontdb` | 0.23.0 | MIT |  | https://github.com/RazrFalcon/fontdb |
| `fontique` | 0.14.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/parley |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 |  | https://github.com/rust-random/getrandom |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 |  | https://github.com/rust-random/getrandom |
| `ghash` | 0.6.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/universal-hashes |
| `glifo` | 0.6.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/vello |
| `gotatun-packet` | 0.1.0 | MPL-2.0 |  | https://github.com/mullvad/gotatun |
| `group` | 0.14.0 | MIT OR Apache-2.0 |  | https://github.com/zkcrypto/group |
| `guillotiere` | 0.7.0 | MIT OR Apache-2.0 | sì | https://github.com/nical/guillotiere |
| `harfrust` | 0.16.2 | MIT | sì | https://github.com/harfbuzz/harfrust |
| `harfrust` | 0.5.2 | MIT |  | https://github.com/harfbuzz/harfrust |
| `hash32` | 0.3.1 | MIT OR Apache-2.0 |  | https://github.com/japaric/hash32 |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 | sì | https://github.com/rust-lang/hashbrown |
| `heapless` | 0.9.4 | MIT OR Apache-2.0 |  | https://github.com/rust-embedded/heapless |
| `hkdf` | 0.13.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/KDFs/ |
| `hmac` | 0.13.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/MACs |
| `hpke` | 0.15.3 | MIT OR Apache-2.0 |  | https://github.com/rozbb/rust-hpke |
| `hybrid-array` | 0.4.16 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/hybrid-array |
| `icu_collections` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_locale_core` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_locale_fallback` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_locale_fallback_data` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_normalizer` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_normalizer_data` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_properties` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_properties_data` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_provider` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_segmenter` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `icu_segmenter_data` | 2.4.0 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `imagesize` | 0.15.0 | MIT |  | https://github.com/Roughsketch/imagesize |
| `indenter` | 0.3.4 | MIT OR Apache-2.0 |  | https://github.com/yaahc/indenter |
| `inout` | 0.2.6 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/utils |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 |  | https://github.com/dtolnay/itoa |
| `jiff` | 1.1.1 | Unlicense OR MIT | sì | https://github.com/BurntSushi/jiff |
| `jiff-core` | 1.1.1 | Unlicense OR MIT | sì | https://github.com/BurntSushi/jiff |
| `jiff-static` | 1.1.1 | Unlicense OR MIT |  | https://github.com/BurntSushi/jiff |
| `jiff-tzdb` | 1.0.0 | Unlicense OR MIT | sì | https://github.com/BurntSushi/jiff |
| `kurbo` | 0.13.2 | Apache-2.0 OR MIT | sì | https://github.com/linebender/kurbo |
| `libc` | 0.2.192 | MIT OR Apache-2.0 |  | https://github.com/rust-lang/libc |
| `libm` | 0.2.16 | MIT | sì | https://github.com/rust-lang/compiler-builtins |
| `linebender_resource_handle` | 0.1.1 | Apache-2.0 OR MIT | sì | https://github.com/linebender/raw_resource_handle |
| `litemap` | 0.8.3 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 |  | https://github.com/Amanieu/parking_lot |
| `log` | 0.4.35 | MIT OR Apache-2.0 | sì | https://github.com/rust-lang/log |
| `managed` | 0.8.0 | 0BSD |  | https://github.com/m-labs/rust-managed.git |
| `memchr` | 2.8.4 | Unlicense OR MIT |  | https://github.com/BurntSushi/memchr |
| `memmap2` | 0.9.12 | MIT OR Apache-2.0 |  | https://github.com/RazrFalcon/memmap2-rs |
| `memoffset` | 0.9.1 | MIT |  | https://github.com/Gilnaa/memoffset |
| `miniz_oxide` | 0.8.9 | MIT OR Zlib OR Apache-2.0 |  | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `miniz_oxide` | 0.9.1 | MIT OR Zlib OR Apache-2.0 |  | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `nix` | 0.31.4 | MIT |  | https://github.com/nix-rust/nix |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | sì | https://github.com/rust-num/num-traits |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | sì | https://github.com/matklad/once_cell |
| `p256` | 0.14.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/elliptic-curves |
| `p384` | 0.14.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/elliptic-curves |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 |  | https://github.com/Amanieu/parking_lot |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 |  | https://github.com/Amanieu/parking_lot |
| `parlance` | 0.1.2 | Apache-2.0 OR MIT | sì | https://github.com/linebender/parley |
| `parley` | 0.14.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/parley |
| `parley_data` | 0.14.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/parley |
| `parley_emoji` | 0.14.0 | MIT | sì | https://github.com/linebender/parley |
| `parley_engine` | 0.14.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/parley |
| `pbkdf2` | 0.13.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/password-hashes |
| `pem-rfc7468` | 1.0.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `peniko` | 0.6.1 | Apache-2.0 OR MIT | sì | https://github.com/linebender/peniko |
| `pico-args` | 0.5.0 | MIT |  | https://github.com/RazrFalcon/pico-args |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT |  | https://github.com/taiki-e/pin-project-lite |
| `pkcs1` | 0.8.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `pkcs8` | 0.11.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `png` | 0.18.1 | MIT OR Apache-2.0 |  | https://github.com/image-rs/image-png |
| `poly1305` | 0.9.1 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/universal-hashes |
| `polycool` | 0.4.0 | MIT OR Apache-2.0 | sì | https://github.com/linebender/kurbo |
| `polyval` | 0.7.3 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/universal-hashes |
| `portable-atomic` | 1.15.0 | Apache-2.0 OR MIT |  | https://github.com/taiki-e/portable-atomic |
| `portable-atomic-util` | 0.2.8 | Apache-2.0 OR MIT |  | https://github.com/taiki-e/portable-atomic-util |
| `potential_utf` | 0.1.6 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `primefield` | 0.14.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/elliptic-curves |
| `primeorder` | 0.14.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/elliptic-curves |
| `proc-macro2` | 1.0.108 | MIT OR Apache-2.0 | sì | https://github.com/dtolnay/proc-macro2 |
| `psl` | 2.1.284 | MIT OR Apache-2.0 |  | https://github.com/addr-rs/psl |
| `psl-types` | 2.0.11 | MIT OR Apache-2.0 |  | https://github.com/addr-rs/psl-types |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | sì | https://github.com/dtolnay/quote |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |  | https://github.com/r-efi/r-efi |
| `rand` | 0.10.5 | MIT OR Apache-2.0 |  | https://github.com/rust-random/rand |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 |  | https://github.com/rust-random/rand_core |
| `rangemap` | 1.10.0 | MIT OR Apache-2.0 |  | https://github.com/jeffparsons/rangemap |
| `read-fonts` | 0.37.0 | MIT OR Apache-2.0 |  | https://github.com/googlefonts/fontations |
| `read-fonts` | 0.47.0 | MIT OR Apache-2.0 | sì | https://github.com/googlefonts/fontations |
| `redox_syscall` | 0.5.18 | MIT |  | https://gitlab.redox-os.org/redox-os/syscall |
| `resvg` | 0.51.0 | Apache-2.0 OR MIT |  | https://github.com/linebender/resvg |
| `rfc6979` | 0.6.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/signatures |
| `rgb` | 0.8.53 | MIT |  | https://github.com/kornelski/rust-rgb |
| `ring` | 0.17.14 | Apache-2.0 AND ISC |  | https://github.com/briansmith/ring |
| `roxmltree` | 0.21.3 | MIT OR Apache-2.0 |  | https://github.com/RazrFalcon/roxmltree |
| `rsa` | 0.10.0 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/RSA |
| `rustc-hash` | 2.1.5 | Apache-2.0 OR MIT |  | https://github.com/rust-lang/rustc-hash |
| `rustc_version` | 0.4.1 | MIT OR Apache-2.0 |  | https://github.com/djc/rustc-version-rs |
| `rustls` | 0.23.49 | Apache-2.0 OR ISC OR MIT |  | https://github.com/rustls/rustls |
| `rustls-pki-types` | 1.16.0 | MIT OR Apache-2.0 |  | https://github.com/rustls/pki-types |
| `rustls-webpki` | 0.103.17 | ISC |  | https://github.com/rustls/webpki |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 |  | https://github.com/bluss/scopeguard |
| `sec1` | 0.8.1 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `self_cell` | 1.3.0 | Apache-2.0 OR GPL-2.0-only |  | https://github.com/Voultapher/self_cell |
| `semver` | 1.0.28 | MIT OR Apache-2.0 |  | https://github.com/dtolnay/semver |
| `serde` | 1.0.230 | MIT OR Apache-2.0 |  | https://github.com/serde-rs/serde |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 |  | https://github.com/serde-rs/serde |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 |  | https://github.com/serde-rs/serde |
| `serde_json` | 1.0.158 | MIT OR Apache-2.0 |  | https://github.com/serde-rs/json |
| `serdect` | 0.4.3 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/hashes |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 |  | https://github.com/comex/rust-shlex |
| `signature` | 3.0.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/traits |
| `simd-adler32` | 0.3.10 | MIT |  | https://github.com/mcountryman/simd-adler32 |
| `simplecss` | 0.2.2 | Apache-2.0 OR MIT |  | https://github.com/linebender/simplecss |
| `siphasher` | 1.0.6 | MIT OR Apache-2.0 |  | https://github.com/jedisct1/rust-siphash |
| `skrifa` | 0.40.0 | MIT OR Apache-2.0 |  | https://github.com/googlefonts/fontations |
| `skrifa` | 0.50.0 | MIT OR Apache-2.0 | sì | https://github.com/googlefonts/fontations |
| `slotmap` | 1.1.1 | Zlib |  | https://github.com/orlp/slotmap |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | sì | https://github.com/smallvec/smallvec |
| `smol_str` | 0.3.7 | MIT OR Apache-2.0 |  | https://github.com/rust-lang/rust-analyzer/tree/master/lib/smol_str |
| `spin` | 0.12.3 | MIT | sì | https://codeberg.org/zesterer/spin |
| `spki` | 0.8.1 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/formats |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | sì | https://github.com/storyyeller/stable_deref_trait |
| `strict-num` | 0.1.1 | MIT |  | https://github.com/RazrFalcon/strict-num |
| `subtle` | 2.6.1 | BSD-3-Clause |  | https://github.com/dalek-cryptography/subtle |
| `svgtypes` | 0.16.2 | Apache-2.0 OR MIT |  | https://github.com/linebender/svgtypes |
| `swash` | 0.2.11 | Apache-2.0 OR MIT |  | https://github.com/dfrg/swash |
| `syn` | 2.0.119 | MIT OR Apache-2.0 |  | https://github.com/dtolnay/syn |
| `syn` | 3.0.10 | MIT OR Apache-2.0 | sì | https://github.com/dtolnay/syn |
| `synstructure` | 0.14.0 | MIT | sì | https://github.com/mystor/synstructure |
| `sys-locale` | 0.3.2 | MIT OR Apache-2.0 |  | https://github.com/1Password/sys-locale |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 |  | https://github.com/dtolnay/thiserror |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 | sì | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 |  | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | 2.0.24 | MIT OR Apache-2.0 | sì | https://github.com/dtolnay/thiserror |
| `tiny-skia` | 0.12.0 | BSD-3-Clause |  | https://github.com/linebender/tiny-skia |
| `tiny-skia-path` | 0.12.0 | BSD-3-Clause |  | https://github.com/linebender/tiny-skia/tree/master/path |
| `tinystr` | 0.8.5 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `tinyvec` | 1.13.3 | Zlib OR Apache-2.0 OR MIT |  | https://github.com/Lokathor/tinyvec |
| `tracing` | 0.1.45 | MIT |  | https://github.com/tokio-rs/tracing |
| `tracing-attributes` | 0.1.32 | MIT |  | https://github.com/tokio-rs/tracing |
| `tracing-core` | 0.1.37 | MIT |  | https://github.com/tokio-rs/tracing |
| `ttf-parser` | 0.25.1 | MIT OR Apache-2.0 |  | https://github.com/harfbuzz/ttf-parser |
| `typenum` | 1.20.1 | MIT OR Apache-2.0 |  | https://github.com/paholg/typenum |
| `unicode-bidi` | 0.3.18 | MIT OR Apache-2.0 |  | https://github.com/servo/unicode-bidi |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | sì | https://github.com/dtolnay/unicode-ident |
| `unicode-linebreak` | 0.1.5 | Apache-2.0 | sì | https://github.com/axelf4/unicode-linebreak |
| `unicode-script` | 0.5.9 | MIT OR Apache-2.0 |  | https://github.com/unicode-rs/unicode-script |
| `unicode-segmentation` | 1.14.0 | MIT OR Apache-2.0 |  | https://github.com/unicode-rs/unicode-segmentation |
| `unicode-width` | 0.2.3 | MIT OR Apache-2.0 |  | https://github.com/unicode-rs/unicode-width |
| `universal-hash` | 0.6.1 | MIT OR Apache-2.0 |  | https://github.com/RustCrypto/traits |
| `untrusted` | 0.9.0 | ISC |  | https://github.com/briansmith/untrusted |
| `usvg` | 0.51.0 | Apache-2.0 OR MIT |  | https://github.com/linebender/resvg |
| `utf8_iter` | 1.1.0 | Apache-2.0 OR MIT | sì | https://github.com/hsivonen/utf8_iter |
| `utf_types` | 1.0.0 | Apache-2.0 OR MIT | sì | https://github.com/hsivonen/utf_types |
| `vello_common` | 0.5.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/vello |
| `vello_cpu` | 0.5.0 | Apache-2.0 OR MIT | sì | https://github.com/linebender/vello |
| `version_check` | 0.9.5 | MIT OR Apache-2.0 |  | https://github.com/SergioBenitez/version_check |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |  | https://github.com/bytecodealliance/wasi |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 |  | https://github.com/rustls/webpki-roots |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_i686_gnullvm` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 |  | https://github.com/microsoft/windows-rs |
| `wnaf` | 0.14.1 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/elliptic-curves |
| `writeable` | 0.6.4 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `x25519-dalek` | 3.0.0 | BSD-3-Clause |  | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/x25519-dalek |
| `yazi` | 0.2.2 | Apache-2.0 OR MIT |  | https://github.com/dfrg/yazi |
| `yoke` | 0.8.4 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `yoke-derive` | 0.8.4 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `zeno` | 0.3.3 | Apache-2.0 OR MIT |  | https://github.com/dfrg/zeno |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |  | https://github.com/google/zerocopy |
| `zerocopy-derive` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |  | https://github.com/google/zerocopy |
| `zerofrom` | 0.1.8 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/utils |
| `zeroize_derive` | 1.5.0 | Apache-2.0 OR MIT |  | https://github.com/RustCrypto/utils |
| `zerotrie` | 0.2.5 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `zerovec` | 0.11.9 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `zerovec-derive` | 0.11.7 | Unicode-3.0 | sì | https://github.com/unicode-org/icu4x |
| `zlib-rs` | 0.6.10 | Zlib |  | https://github.com/trifectatechfoundation/zlib-rs |
| `zmij` | 1.0.23 | MIT |  | https://github.com/dtolnay/zmij |
| `zune-core` | 0.5.6 | MIT OR Apache-2.0 OR Zlib | sì | https://github.com/etemesi254/zune-image |
| `zune-jpeg` | 0.5.19 | MIT OR Apache-2.0 OR Zlib | sì | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |
