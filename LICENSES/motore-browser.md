# Componenti del motore di NOVA Browser

`browser/nova-engine` è [Servo](../docs/browser/motore.md) in un processo isolato. Non fa parte di NOVA OS: `cargo nova engine` ne prepara un pacchetto a parte, con il testo di tutte le licenze in `licenze.txt`. Verificato il 28 dicembre 2026. Oggi non viene distribuito.

## Librerie di Ubuntu 24.04

Copiate nel pacchetto senza modifiche, dai pacchetti installati sul computer che lo prepara. Le versioni sono quelle della prima prova. `libfreetype6` lì aveva una versione modificata da chi gestisce l'ambiente di prova, non quella ufficiale: **un pacchetto da pubblicare va preparato su un'installazione pulita di Ubuntu.** Solo il motore le usa. La licenza è quella della libreria copiata: gli stessi sorgenti possono contenere programmi con licenze diverse, che qui mancano.

| Pacchetto | Versione | Sorgente | Licenza (SPDX) | Uso |
|---|---|---|---|---|
| `ca-certificates` | 20261130ubuntu0.24.04.1 | `ca-certificates` | MPL-2.0 | Servo la richiede per avviarsi |
| `libbrotli1` | 1.1.0-2ubuntu0.1 | `brotli` | MIT | compressione dei caratteri |
| `libbsd0` | 0.12.1-1build1.1 | `libbsd` | BSD-3-Clause AND BSD-2-Clause AND ISC | richiesta da `libedit2` |
| `libbz2-1.0` | 1.0.8-5.1ubuntu0.1 | `bzip2` | bzip2-1.0.6 | compressione dei caratteri |
| `libc6` | 2.39-0ubuntu8.13 | `glibc` | LGPL-2.1-or-later | libreria C |
| `libdrm-amdgpu1` | 2.4.125-1ubuntu0.1~24.04.2 | `libdrm` | MIT | richiesta da Mesa |
| `libdrm-intel1` | 2.4.125-1ubuntu0.1~24.04.2 | `libdrm` | MIT | richiesta da Mesa |
| `libdrm2` | 2.4.125-1ubuntu0.1~24.04.2 | `libdrm` | MIT | richiesta da Mesa |
| `libedit2` | 3.1-20230828-1build1 | `libedit` | BSD-3-Clause | richiesta da LLVM |
| `libegl-mesa0` | 25.2.8-0ubuntu0.24.04.5 | `mesa` | MIT | disegno |
| `libegl1` | 1.7.0-1build1 | `libglvnd` | MIT | sceglie chi disegna |
| `libelf1t64` | 0.190-1.1ubuntu0.2 | `elfutils` | LGPL-3.0-or-later OR GPL-2.0-or-later | richiesta da Mesa |
| `libexpat1` | 2.6.1-2ubuntu0.9 | `expat` | MIT | lettura delle impostazioni dei caratteri |
| `libffi8` | 3.4.6-1build1 | `libffi` | MIT | richiesta da LLVM |
| `libfontconfig1` | 2.15.0-1.1ubuntu2 | `fontconfig` | HPND-sell-variant | ricerca dei caratteri |
| `libfreetype6` | 2.13.2+dfsg-1ubuntu0.2anthropic2 | `freetype` | FTL OR GPL-2.0-or-later | disegno dei caratteri |
| `libgbm1` | 25.2.8-0ubuntu0.24.04.5 | `mesa` | MIT | richiesta da Mesa |
| `libgcc-s1` | 14.2.0-4ubuntu2~24.04.2 | `gcc-14` | GPL-3.0-or-later WITH GCC-exception-3.1 | libreria del compilatore |
| `libgles2` | 1.7.0-1build1 | `libglvnd` | MIT | sceglie chi disegna |
| `libglvnd0` | 1.7.0-1build1 | `libglvnd` | MIT | sceglie chi disegna |
| `libicu74` | 74.2-1ubuntu3.3 | `icu` | Unicode-3.0 | richiesta da `libxml2` |
| `libllvm20` | 1:20.1.2-0ubuntu1~24.04.3 | `llvm-toolchain-20` | Apache-2.0 WITH LLVM-exception | prepara i programmi con cui Mesa disegna |
| `liblzma5` | 5.6.1+really5.4.5-1ubuntu0.4 | `xz-utils` | pubblico dominio | richiesta da `libxml2` |
| `libmd0` | 1.1.0-2build1.1 | `libmd` | BSD-3-Clause AND ISC | richiesta da `libbsd0` |
| `libpciaccess0` | 0.17-3ubuntu0.24.04.3 | `libpciaccess` | MIT | richiesta da `libdrm-intel1` |
| `libpng16-16t64` | 1.6.43-5ubuntu0.7 | `libpng1.6` | libpng-2.0 | caratteri con immagini |
| `libsensors5` | 1:3.6.0-9build1 | `lm-sensors` | LGPL-2.1-or-later | richiesta da Mesa |
| `libstdc++6` | 14.2.0-4ubuntu2~24.04.2 | `gcc-14` | GPL-3.0-or-later WITH GCC-exception-3.1 | libreria C++ |
| `libtinfo6` | 6.4+20240113-1ubuntu2.2 | `ncurses` | X11-distribute-modifications-variant | richiesta da LLVM |
| `libwayland-client0` | 1.22.0-2.1build1 | `wayland` | MIT | richiesta da Mesa |
| `libx11-xcb1` | 2:1.8.7-1ubuntu0.1 | `libx11` | MIT | richiesta da Mesa |
| `libxau6` | 1:1.0.9-1build6 | `libxau` | MIT | richiesta da Mesa |
| `libxcb-dri3-0` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxcb-present0` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxcb-randr0` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxcb-shm0` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxcb-sync1` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxcb-xfixes0` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxcb1` | 1.15-1ubuntu2 | `libxcb` | MIT | richiesta da Mesa |
| `libxdmcp6` | 1:1.1.3-0ubuntu6 | `libxdmcp` | MIT | richiesta da Mesa |
| `libxml2` | 2.9.14+dfsg-1.3ubuntu3.10 | `libxml2` | MIT | richiesta da LLVM |
| `libxshmfence1` | 1.3-1build5 | `libxshmfence` | MIT | richiesta da Mesa |
| `libzstd1` | 1.5.5+dfsg2-2ubuntu0.1 | `libzstd` | BSD-3-Clause OR GPL-2.0-only | richiesta da Mesa |
| `mesa-libgallium` | 25.2.8-0ubuntu0.24.04.5 | `mesa` | MIT | disegno con il processore |
| `zlib1g` | 1:1.3.dfsg-3.1ubuntu2.3 | `zlib` | Zlib | compressione |

Molte non servono a disegnare: Mesa le richiede per avviarsi. Una versione di Mesa preparata per questo solo uso ne toglierebbe la maggior parte.

I caratteri vengono da `fonts-inter` 4.0+ds-1 (OFL-1.1) e `fonts-dejavu-core` 2.37-8 (Bitstream Vera, permissiva), senza modifiche. Per gli altri alfabeti ci sono i Noto Sans del sistema (OFL-1.1), in `graphics/nova-renderer/assets`.

## Che cosa comportano

- **LGPL** (`glibc`, `libelf`, `libsensors`): chi riceve il pacchetto deve poter avere il sorgente di queste librerie e sostituirle. Sono file separati, quindi si possono sostituire. **Prima di pubblicare il pacchetto va deciso come offrire i sorgenti.**
- **MPL-2.0** (Servo, SpiderMonkey e altre): i sorgenti dei file con questa licenza devono restare disponibili, comprese le nostre modifiche. L'unica modificata è `servo-net`: sorgente e modifiche sono in [`third_party`](../third_party/README.md).
- `libgcc` e `libstdc++` hanno un'eccezione: non estendono la GPL ai programmi che le usano.

## Come ricompilare

```sh
cargo nova engine --test
```

Le versioni e le impronte delle librerie Rust sono in `browser/nova-engine/Cargo.lock`. SpiderMonkey si compila dai sorgenti di `mozjs_sys`.

## Librerie in Rust

Generato da `scripts/browser/licenze_motore.py`: questa parte non va modificata a mano. Arrivano da crates.io, senza modifiche tranne `servo-net`. La licenza è quella che dichiarano.

| Componente | Versione | Licenza (SPDX) | Fonte |
|---|---|---|---|
| `accesskit` | 0.24.1 | MIT OR Apache-2.0 | https://github.com/AccessKit/accesskit |
| `addr2line` | 0.27.1 | Apache-2.0 OR MIT | https://github.com/gimli-rs/addr2line |
| `adler2` | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | https://github.com/oyvindln/adler2 |
| `adler32furious` | 0.1.2 | MIT OR Apache-2.0 | https://github.com/srijs/adler32furious |
| `aead` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `aes` | 0.9.4 | MIT OR Apache-2.0 | https://github.com/RustCrypto/block-ciphers |
| `aes-gcm` | 0.11.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs |
| `aes-kw` | 0.3.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/key-wraps |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| `aligned` | 0.4.3 | MIT OR Apache-2.0 | https://github.com/rust-embedded-community/aligned |
| `aligned-vec` | 0.6.4 | MIT | https://github.com/sarah-ek/aligned-vec/ |
| `alloc-no-stdlib` | 3.0.0 | BSD-3-Clause | https://github.com/dropbox/rust-alloc-no-stdlib |
| `alloc-stdlib` | 0.3.0 | BSD-3-Clause | https://github.com/dropbox/rust-alloc-no-stdlib |
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 | https://github.com/zakarumych/allocator-api2 |
| `android_system_properties` | 0.1.7 | MIT OR Apache-2.0 | https://github.com/nical/android_system_properties |
| `anstream` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle` | 1.0.15 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle-parse` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle-query` | 1.1.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle-wincon` | 3.0.12 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anyhow` | 1.0.105 | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |
| `app_units` | 0.7.8 | MPL-2.0 | https://github.com/servo/app_units |
| `arbitrary` | 1.5.0 | MIT OR Apache-2.0 | https://github.com/rust-fuzz/arbitrary/ |
| `arg_enum_proc_macro` | 0.3.4 | MIT | https://github.com/lu-zero/arg_enum_proc_macro |
| `argon2` | 0.6.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/password-hashes |
| `arrayref` | 0.3.9 | BSD-2-Clause | https://github.com/droundy/arrayref |
| `arraystring` | 0.3.0 | MIT OR Apache-2.0 | https://github.com/paulocsanz/arraystring |
| `arrayvec` | 0.7.9 | MIT OR Apache-2.0 | https://github.com/bluss/arrayvec |
| `as-slice` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/japaric/as-slice |
| `async-compression` | 0.4.55 | MIT OR Apache-2.0 | https://github.com/Nullus157/async-compression |
| `async-recursion` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/dcchut/async-recursion |
| `async-tungstenite` | 0.35.0 | MIT | https://github.com/sdroege/async-tungstenite |
| `atomic-waker` | 1.1.2 | Apache-2.0 OR MIT | https://github.com/smol-rs/atomic-waker |
| `atomic_refcell` | 0.1.14 | Apache-2.0 OR MIT | https://github.com/mozilla/atomic_refcell |
| `autocfg` | 1.5.2 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| `av-scenechange` | 0.14.1 | MIT | https://github.com/rust-av/av-scenechange |
| `av1-grain` | 0.2.5 | BSD-2-Clause | https://github.com/rust-av/av1-grain |
| `avif-serialize` | 0.8.9 | BSD-3-Clause | https://github.com/kornelski/avif-serialize |
| `aws-lc-rs` | 1.20.0 | ISC AND (Apache-2.0 OR ISC) | https://github.com/aws/aws-lc-rs |
| `aws-lc-sys` | 0.48.0 | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | https://github.com/aws/aws-lc-rs |
| `backtrace` | 0.3.77 | MIT OR Apache-2.0 | https://github.com/rust-lang/backtrace-rs |
| `base16ct` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `base64` | 0.22.1 | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 |
| `base64` | 0.23.1 | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 |
| `base64ct` | 1.8.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `bincode` | 1.3.3 | MIT | https://github.com/servo/bincode |
| `bindgen` | 0.72.1 | BSD-3-Clause | https://github.com/rust-lang/rust-bindgen |
| `bit_field` | 0.10.4 | MIT OR Apache-2.0 | https://github.com/phil-opp/rust-bit-field |
| `bitflags` | 1.3.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| `bitstream-io` | 4.10.0 | MIT OR Apache-2.0 | https://github.com/tuffy/bitstream-io |
| `blake2` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `block-buffer` | 0.10.4 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `block-buffer` | 0.12.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `block-padding` | 0.4.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `block2` | 0.6.2 | MIT | https://github.com/madsmtm/objc2 |
| `brotli` | 9.1.6 | BSD-3-Clause AND MIT | https://github.com/dropbox/rust-brotli |
| `brotli-decompressor` | 6.4.2 | BSD-3-Clause OR MIT | https://github.com/dropbox/rust-brotli-decompressor |
| `bs58` | 0.5.1 | MIT OR Apache-2.0 | https://github.com/Nullus157/bs58-rs |
| `buf-read-ext` | 0.4.0 | MIT OR Apache-2.0 | https://github.com/mikedilger/buf-read-ext |
| `build-parallel` | 0.1.2 | MIT OR Apache-2.0 | https://github.com/jrmuizel/build-parallel |
| `built` | 0.8.1 | MIT | https://github.com/lukaslueg/built |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo |
| `byte-slice-cast` | 1.2.3 | MIT | https://github.com/sdroege/bytes-num-slice-cast |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| `bytemuck_derive` | 1.12.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| `byteorder` | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| `byteorder-lite` | 0.1.0 | Unlicense OR MIT | https://github.com/image-rs/byteorder-lite |
| `bytes` | 1.12.2 | MIT | https://github.com/tokio-rs/bytes |
| `calendrical_calculations` | 0.2.4 | Apache-2.0 | https://github.com/unicode-org/icu4x |
| `cbc` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/block-modes |
| `cbindgen` | 0.29.4 | MPL-2.0 | https://github.com/mozilla/cbindgen |
| `cc` | 1.16.0 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `cexpr` | 0.6.0 | Apache-2.0 OR MIT | https://github.com/jethrogb/rust-cexpr |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| `cfg_aliases` | 0.2.2 | MIT | https://github.com/katharostech/cfg_aliases |
| `cgl` | 0.3.2 | MIT  OR  Apache-2.0 | https://github.com/servo/cgl-rs |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/stream-ciphers |
| `chacha20poly1305` | 0.11.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs |
| `chardetng` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/chardetng |
| `chrono` | 0.4.46 | MIT OR Apache-2.0 | https://github.com/chronotope/chrono |
| `cipher` | 0.5.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `clang-sys` | 1.9.1 | Apache-2.0 | https://github.com/KyleMayes/clang-sys |
| `clap` | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `clap_builder` | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `clap_lex` | 1.1.2 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `cmake` | 0.1.58 | MIT OR Apache-2.0 | https://github.com/rust-lang/cmake-rs |
| `cmov` | 0.5.4 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `cobs` | 0.3.0 | MIT OR Apache-2.0 | https://github.com/jamesmunns/cobs.rs |
| `color` | 0.3.3 | Apache-2.0 OR MIT | https://github.com/linebender/color |
| `color_quant` | 1.1.0 | MIT | https://github.com/image-rs/color_quant.git |
| `colorchoice` | 1.0.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `compression-codecs` | 0.4.50 | MIT OR Apache-2.0 | https://github.com/Nullus157/async-compression |
| `compression-core` | 0.4.34 | MIT OR Apache-2.0 | https://github.com/Nullus157/async-compression |
| `const-oid` | 0.10.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `content-security-policy` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/rust-ammonia/rust-content-security-policy |
| `cookie` | 0.16.2 | MIT OR Apache-2.0 | https://github.com/SergioBenitez/cookie-rs |
| `cookie` | 0.18.4 | MIT OR Apache-2.0 | https://github.com/SergioBenitez/cookie-rs |
| `core-foundation` | 0.10.1 | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-foundation` | 0.9.4 | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-foundation-sys` | 0.8.7 | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-graphics` | 0.23.2 | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-graphics-types` | 0.1.3 | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-text` | 20.1.0 | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core_detect` | 1.0.0 | MIT OR Apache-2.0 | https://github.com/thomcc/core_detect |
| `core_maths` | 0.1.1 | MIT | https://github.com/robertbastian/core_maths |
| `cpubits` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `cpufeatures` | 0.2.17 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `cpufeatures` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast |
| `crossbeam-channel` | 0.5.17 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-deque` | 0.8.8 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-epoch` | 0.9.21 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crunchy` | 0.2.4 | MIT | https://github.com/eira-fransham/crunchy |
| `crypto-bigint` | 0.7.12 | Apache-2.0 OR MIT | https://github.com/RustCrypto/crypto-bigint |
| `crypto-common` | 0.1.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `crypto-common` | 0.2.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `crypto-primes` | 0.7.2 | Apache-2.0 OR MIT | https://github.com/entropyxyz/crypto-primes |
| `cshake` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/XOFs |
| `cssparser` | 0.38.0 | MPL-2.0 | https://github.com/servo/rust-cssparser |
| `cssparser-macros` | 0.7.1 | MPL-2.0 | https://github.com/servo/rust-cssparser |
| `ctr` | 0.10.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/block-modes |
| `ctutils` | 0.4.9 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `curve25519-dalek` | 5.1.1 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/curve25519-dalek |
| `curve25519-dalek-derive` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/dalek-cryptography/curve25519-dalek |
| `darling` | 0.20.11 | MIT | https://github.com/TedDriggs/darling |
| `darling` | 0.24.1 | MIT | https://github.com/TedDriggs/darling |
| `darling_core` | 0.20.11 | MIT | https://github.com/TedDriggs/darling |
| `darling_core` | 0.24.1 | MIT | https://github.com/TedDriggs/darling |
| `darling_macro` | 0.20.11 | MIT | https://github.com/TedDriggs/darling |
| `darling_macro` | 0.24.1 | MIT | https://github.com/TedDriggs/darling |
| `data-encoding` | 2.11.1 | MIT | https://github.com/ia0/data-encoding |
| `data-url` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `dbl` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `der` | 0.8.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `deranged` | 0.5.9 | MIT OR Apache-2.0 | https://github.com/jhpratt/deranged |
| `derive_more` | 2.1.1 | MIT | https://github.com/JelteF/derive_more |
| `derive_more-impl` | 2.1.1 | MIT | https://github.com/JelteF/derive_more |
| `digest` | 0.10.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `digest` | 0.11.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `diplomat` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/rust-diplomat/diplomat |
| `diplomat-runtime` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/rust-diplomat/diplomat |
| `diplomat_core` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/rust-diplomat/diplomat |
| `dispatch2` | 0.3.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `displaydoc` | 0.2.7 | MIT OR Apache-2.0 | https://github.com/yaahc/displaydoc |
| `dlib` | 0.5.3 | MIT | https://github.com/elinorbgr/dlib |
| `dpi` | 0.1.2 | Apache-2.0 AND MIT | https://github.com/rust-windowing/winit |
| `dtoa` | 1.0.11 | MIT OR Apache-2.0 | https://github.com/dtolnay/dtoa |
| `dtoa-short` | 0.3.5 | MPL-2.0 | https://github.com/upsuper/dtoa-short |
| `dunce` | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://gitlab.com/kornelski/dunce |
| `dwrote` | 0.11.5 | MPL-2.0 | https://github.com/servo/dwrote-rs |
| `dyn-clone` | 1.0.20 | MIT OR Apache-2.0 | https://github.com/dtolnay/dyn-clone |
| `ecdsa` | 0.17.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures |
| `ed25519` | 3.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures |
| `ed25519-dalek` | 3.0.0 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/ed25519-dalek |
| `ed448` | 0.5.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures |
| `ed448-goldilocks` | 0.14.0-pre.15 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves/tree/master/ed448-goldilocks |
| `either` | 1.19.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/either |
| `elliptic-curve` | 0.14.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/traits |
| `embedded-io` | 0.4.0 | MIT OR Apache-2.0 | https://github.com/embassy-rs/embedded-io |
| `embedded-io` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/rust-embedded/embedded-hal |
| `encoding_c` | 0.9.8 | Apache-2.0 OR MIT | https://github.com/hsivonen/encoding_c |
| `encoding_c_mem` | 0.2.6 | Apache-2.0 OR MIT | https://github.com/hsivonen/encoding_c_mem |
| `encoding_rs` | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://github.com/hsivonen/encoding_rs |
| `enumn` | 0.1.14 | MIT OR Apache-2.0 | https://github.com/dtolnay/enumn |
| `env_filter` | 2.1.0 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| `env_logger` | 0.11.13 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| `equator` | 0.4.2 | MIT | https://github.com/sarah-ek/equator/ |
| `equator-macro` | 0.4.2 | MIT | https://github.com/sarah-ek/equator/ |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| `errno` | 0.3.15 | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno |
| `etagere` | 0.2.15 | MIT OR Apache-2.0 | https://github.com/nical/etagere |
| `euclid` | 0.22.14 | MIT OR Apache-2.0 | https://github.com/servo/euclid |
| `exr` | 1.74.3 | BSD-3-Clause | https://github.com/johannesvollmer/exrs |
| `extended` | 0.1.0 | MIT | https://github.com/depp/extended-rs |
| `fallible-iterator` | 0.3.0 | MIT OR Apache-2.0 | https://github.com/sfackler/rust-fallible-iterator |
| `fallible-streaming-iterator` | 0.1.9 | MIT OR Apache-2.0 | https://github.com/sfackler/fallible-streaming-iterator |
| `fastrand` | 2.5.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand |
| `fdeflate` | 0.3.7 | MIT OR Apache-2.0 | https://github.com/image-rs/fdeflate |
| `fearless_simd` | 0.4.1 | Apache-2.0 OR MIT | https://github.com/linebender/fearless_simd |
| `ff` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/zkcrypto/ff |
| `fft-convolver` | 0.4.0 | MIT | https://github.com/neodsp/fft-convolver |
| `fiat-crypto` | 0.3.0 | MIT OR Apache-2.0 OR BSD-1-Clause | https://github.com/mit-plv/fiat-crypto |
| `filetime` | 0.2.30 | MIT OR Apache-2.0 | https://github.com/alexcrichton/filetime |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `fixed_decimal` | 0.7.3 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `fixedbitset` | 0.5.9 | MIT OR Apache-2.0 | https://github.com/petgraph/fixedbitset |
| `flate2` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/rust-lang/flate2-rs |
| `float-cmp` | 0.9.0 | MIT | https://github.com/mikedilger/float-cmp |
| `fnv` | 1.0.7 | Apache-2.0  OR  MIT | https://github.com/servo/rust-fnv |
| `foldhash` | 0.1.5 | Zlib | https://github.com/orlp/foldhash |
| `foldhash` | 0.2.0 | Zlib | https://github.com/orlp/foldhash |
| `font-types` | 0.12.7 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| `fontconfig-parser` | 0.5.9 | MIT | https://github.com/Riey/fontconfig-parser |
| `fontdb` | 0.24.0 | MIT | https://github.com/RazrFalcon/fontdb |
| `fontsan` | 0.7.0 | BSD-3-Clause | https://github.com/servo/fontsan |
| `foreign-types` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/sfackler/foreign-types |
| `foreign-types-macros` | 0.2.4 | MIT OR Apache-2.0 | https://github.com/sfackler/foreign-types |
| `foreign-types-shared` | 0.3.1 | MIT OR Apache-2.0 | https://github.com/sfackler/foreign-types |
| `form_urlencoded` | 1.2.3 | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `freetype` | 0.8.0 | MIT OR Apache-2.0 | https://github.com/servo/rust-freetype |
| `freetype-sys` | 0.23.0 | MIT | https://github.com/PistonDevelopers/freetype-sys.git |
| `fst` | 0.4.7 | Unlicense OR MIT | https://github.com/BurntSushi/fst |
| `futures` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-channel` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-core` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-io` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-sink` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-task` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-util` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `gaol` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/servo/gaol |
| `generic-array` | 0.14.7 | MIT | https://github.com/fizyk20/generic-array.git |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `getrandom` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `ghash` | 0.6.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes |
| `gif` | 0.14.2 | MIT OR Apache-2.0 | https://github.com/image-rs/image-gif |
| `gimli` | 0.34.1 | MIT OR Apache-2.0 | https://github.com/gimli-rs/gimli |
| `gl_generator` | 0.14.0 | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| `gleam` | 0.15.1 | MIT OR Apache-2.0 | https://github.com/servo/gleam |
| `glifo` | 0.3.0 | Apache-2.0 OR MIT | https://github.com/linebender/vello |
| `glob` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/rust-lang/glob |
| `glow` | 0.17.0 | MIT OR Apache-2.0 OR Zlib | https://github.com/grovesNL/glow |
| `glslopt` | 0.1.14 | MIT | https://github.com/jamienicol/glslopt-rs |
| `group` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/zkcrypto/group |
| `guillotiere` | 0.7.0 | MIT OR Apache-2.0 | https://github.com/nical/guillotiere |
| `h2` | 0.4.21 | MIT | https://github.com/hyperium/h2 |
| `half` | 2.7.1 | MIT OR Apache-2.0 | https://github.com/VoidStarKat/half-rs |
| `harfrust` | 0.15.0 | MIT | https://github.com/harfbuzz/harfrust |
| `hash2curve` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `hashbrown` | 0.12.3 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashbrown` | 0.15.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashlink` | 0.11.1 | MIT OR Apache-2.0 | https://github.com/djc/hashlink |
| `headers` | 0.4.2 | MIT | https://github.com/hyperium/headers |
| `headers-core` | 0.3.0 | MIT | https://github.com/hyperium/headers |
| `heck` | 0.4.1 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| `heck` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| `hermit-abi` | 0.5.3 | MIT OR Apache-2.0 | https://github.com/hermit-os/hermit-rs |
| `hex` | 0.4.3 | MIT OR Apache-2.0 | https://github.com/KokaKiwi/rust-hex |
| `hkdf` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/KDFs/ |
| `hmac` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/MACs |
| `html5ever` | 0.40.1 | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `http` | 1.6.0 | MIT OR Apache-2.0 | https://github.com/hyperium/http |
| `http-body` | 1.1.0 | MIT | https://github.com/hyperium/http-body |
| `http-body-util` | 0.1.5 | MIT | https://github.com/hyperium/http-body |
| `httparse` | 1.10.1 | MIT OR Apache-2.0 | https://github.com/seanmonstar/httparse |
| `httpdate` | 1.0.4 | MIT OR Apache-2.0 | https://github.com/pyfisch/httpdate |
| `hybrid-array` | 0.4.16 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hybrid-array |
| `hyper` | 1.13.1 | MIT | https://github.com/hyperium/hyper |
| `hyper-rustls` | 0.27.11 | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/hyper-rustls |
| `hyper-util` | 0.1.22 | MIT | https://github.com/hyperium/hyper-util |
| `iana-time-zone` | 0.1.65 | MIT OR Apache-2.0 | https://github.com/strawlab/iana-time-zone |
| `iana-time-zone-haiku` | 0.1.2 | MIT OR Apache-2.0 | https://github.com/strawlab/iana-time-zone |
| `icu_calendar` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_calendar_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_capi` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_casemap` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_casemap_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_collator` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_collator_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_collections` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_datetime` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_datetime_data` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_decimal` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_decimal_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_experimental` | 0.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_experimental_data` | 0.4.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_list` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_list_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_locale` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_locale_core` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_locale_data` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_normalizer` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_normalizer_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_pattern` | 0.4.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_plurals` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_plurals_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_properties` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_properties_data` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_provider` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_provider_adapters` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_segmenter` | 2.1.2 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_segmenter_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_time` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_time_data` | 2.1.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `ident_case` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/TedDriggs/ident_case |
| `idna` | 1.1.0 | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `idna_adapter` | 1.2.1 | Apache-2.0 OR MIT | https://github.com/hsivonen/idna_adapter |
| `image` | 0.25.10 | MIT OR Apache-2.0 | https://github.com/image-rs/image |
| `image-webp` | 0.2.5 | MIT OR Apache-2.0 | https://github.com/image-rs/image-webp |
| `imagesize` | 0.15.0 | MIT | https://github.com/Roughsketch/imagesize |
| `imgref` | 1.12.3 | CC0-1.0 OR Apache-2.0 | https://github.com/kornelski/imgref |
| `imsz` | 0.4.1 | MIT | https://github.com/panzi/imsz |
| `indexmap` | 1.9.3 | Apache-2.0 OR MIT | https://github.com/bluss/indexmap |
| `indexmap` | 2.15.0 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| `inout` | 0.2.6 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `interpolate_name` | 0.2.4 | MIT | https://github.com/lu-zero/interpolate_name |
| `inventory` | 0.3.29 | MIT OR Apache-2.0 | https://github.com/dtolnay/inventory |
| `ipc-channel` | 0.23.2 | MIT OR Apache-2.0 | https://github.com/servo/ipc-channel |
| `ipnet` | 2.12.3 | MIT OR Apache-2.0 | https://github.com/krisprice/ipnet |
| `is_terminal_polyfill` | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/is_terminal_polyfill |
| `itertools` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools |
| `itertools` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools |
| `itertools` | 0.15.0 | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| `ixdtf` | 0.6.7 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `jiff` | 0.2.46 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff` | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-core` | 0.1.8 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-core` | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-static` | 0.2.46 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-static` | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-tzdb` | 0.1.10 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-tzdb` | 1.0.0 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-tzdb-platform` | 0.1.3 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-tzdb-platform` | 1.0.0 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jni` | 0.22.5 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-macros` | 0.22.5 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-sys` | 0.4.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jni-sys-macros` | 0.4.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jobserver` | 0.1.36 | MIT OR Apache-2.0 | https://github.com/rust-lang/jobserver-rs |
| `js-sys` | 0.3.108 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys |
| `k12` | 0.5.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/XOFs |
| `keccak` | 0.2.4 | Apache-2.0 OR MIT | https://github.com/RustCrypto/sponges |
| `kem` | 0.3.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/traits |
| `keyboard-types` | 0.8.3 | MIT OR Apache-2.0 | https://github.com/rust-windowing/keyboard-types |
| `khronos_api` | 3.1.0 | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| `kurbo` | 0.13.2 | Apache-2.0 OR MIT | https://github.com/linebender/kurbo |
| `lazy_static` | 1.5.1 | MIT OR Apache-2.0 | https://github.com/rust-lang-nursery/lazy-static.rs |
| `leb128fmt` | 0.1.0 | MIT OR Apache-2.0 | https://github.com/bluk/leb128fmt |
| `lebe` | 0.5.3 | BSD-3-Clause | https://github.com/johannesvollmer/lebe |
| `libc` | 0.2.192 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| `libfuzzer-sys` | 0.4.13 | (MIT OR Apache-2.0) AND NCSA | https://github.com/rust-fuzz/libfuzzer |
| `libloading` | 0.8.9 | ISC | https://github.com/nagisa/rust_libloading/ |
| `libm` | 0.2.16 | MIT | https://github.com/rust-lang/compiler-builtins |
| `libsqlite3-sys` | 0.36.0 | MIT | https://github.com/rusqlite/rusqlite |
| `libz-sys` | 1.1.33 | MIT OR Apache-2.0 | https://github.com/rust-lang/libz-sys |
| `linebender_resource_handle` | 0.1.1 | Apache-2.0 OR MIT | https://github.com/linebender/raw_resource_handle |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `litemap` | 0.8.3 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `log` | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| `loop9` | 0.1.5 | MIT | https://gitlab.com/kornelski/loop9.git |
| `mach2` | 0.7.0 | BSD-2-Clause OR MIT OR Apache-2.0 | https://github.com/JohnTitor/mach2 |
| `malloc_buf` | 0.0.6 | MIT | https://github.com/SSheldon/malloc_buf |
| `malloc_size_of_derive` | 0.1.3 | MIT OR Apache-2.0 | https://github.com/bholley/malloc_size_of_derive |
| `markup5ever` | 0.40.0 | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `matrixmultiply` | 0.3.11 | MIT OR Apache-2.0 | https://github.com/bluss/matrixmultiply/ |
| `maybe-rayon` | 0.1.1 | MIT | https://github.com/shssoichiro/maybe-rayon |
| `memchr` | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| `memmap2` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/RazrFalcon/memmap2-rs |
| `mime` | 0.3.18 | MIT OR Apache-2.0 | https://github.com/hyperium/mime |
| `mime_guess` | 2.0.5 | MIT | https://github.com/abonander/mime_guess |
| `minimal-lexical` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/Alexhuszagh/minimal-lexical |
| `miniz_oxide` | 0.8.9 | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `miniz_oxide` | 0.9.1 | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `mio` | 1.2.6 | MIT | https://github.com/tokio-rs/mio |
| `ml-dsa` | 0.1.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures |
| `ml-kem` | 0.3.8 | Apache-2.0 OR MIT | https://github.com/RustCrypto/KEMs |
| `module-lattice` | 0.2.7 | Apache-2.0 OR MIT | https://github.com/RustCrypto/KEMs |
| `moxcms` | 0.8.2 | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/moxcms.git |
| `mozjs` | 0.28.0 | MPL-2.0 | https://github.com/servo/mozjs/ |
| `mozjs_collator_glue` | 153.8.0 | MPL-2.0 | https://github.com/servo/mozjs |
| `mozjs_icu_collator` | 153.8.0 | Unicode-3.0 | https://github.com/servo/mozjs |
| `mozjs_icu_collator_data` | 153.8.0 | Unicode-3.0 | https://github.com/servo/mozjs |
| `mozjs_icu_collections` | 153.8.0 | Unicode-3.0 | https://github.com/servo/mozjs |
| `mozjs_icu_normalizer` | 153.8.0 | Unicode-3.0 | https://github.com/servo/mozjs |
| `mozjs_icu_normalizer_data` | 153.8.0 | Unicode-3.0 | https://github.com/servo/mozjs |
| `mozjs_locale_glue` | 153.8.0 | MPL-2.0 | https://github.com/servo/mozjs |
| `mozjs_normalizer_glue` | 153.8.0 | MPL-2.0 | https://github.com/servo/mozjs |
| `mozjs_properties_glue` | 153.8.0 | MPL-2.0 | https://github.com/servo/mozjs |
| `mozjs_sys` | 153.8.0-0 | MPL-2.0 | https://github.com/servo/mozjs/ |
| `mozjs_unicode_bidi_ffi` | 153.8.0 | MPL-2.0 | https://github.com/servo/mozjs |
| `mozjs_utf16_iter` | 153.8.0 | Apache-2.0 OR MIT | https://github.com/servo/mozjs |
| `mozjs_utf8_iter` | 153.8.0 | Apache-2.0 OR MIT | https://github.com/servo/mozjs |
| `multiversion` | 0.8.1 | MIT OR Apache-2.0 | https://github.com/calebzulawski/multiversion |
| `multiversion` | 0.9.2 | MIT OR Apache-2.0 | https://github.com/calebzulawski/multiversion |
| `multiversion-macros` | 0.8.1 | MIT OR Apache-2.0 | https://github.com/calebzulawski/multiversion |
| `multiversion-macros` | 0.9.2 | MIT OR Apache-2.0 | https://github.com/calebzulawski/multiversion |
| `multiversion_no_op` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/multiversion_no_op |
| `ndarray` | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-ndarray/ndarray |
| `new_debug_unreachable` | 1.0.6 | MIT | https://github.com/mbrubeck/rust-debug-unreachable |
| `no_std_io2` | 0.9.4 | Apache-2.0 OR MIT | https://github.com/wcampbell0x2a/no-std-io2 |
| `nom` | 7.1.3 | MIT | https://github.com/Geal/nom |
| `nom` | 8.0.0 | MIT | https://github.com/rust-bakery/nom |
| `nom-language` | 0.1.0 | MIT | https://github.com/rust-bakery/nom |
| `nom-rfc8288` | 0.4.0 | MIT OR Apache-2.0 | https://github.com/mishazharov/nom-rfc8288 |
| `non-empty-iter` | 0.3.1 | MIT | https://github.com/nekitdev/non-empty-iter |
| `non-empty-slice` | 0.6.0 | MIT | https://github.com/nekitdev/non-empty-slice |
| `non-zero-size` | 0.2.0 | MIT | https://github.com/nekitdev/non-zero-size |
| `noop_proc_macro` | 0.3.0 | MIT | https://github.com/lu-zero/noop_proc_macro |
| `num-bigint` | 0.4.8 | MIT OR Apache-2.0 | https://github.com/rust-num/num-bigint |
| `num-complex` | 0.4.6 | MIT OR Apache-2.0 | https://github.com/rust-num/num-complex |
| `num-conv` | 0.2.2 | MIT OR Apache-2.0 | https://github.com/jhpratt/num-conv |
| `num-derive` | 0.4.2 | MIT OR Apache-2.0 | https://github.com/rust-num/num-derive |
| `num-integer` | 0.1.47 | MIT OR Apache-2.0 | https://github.com/rust-num/num-integer |
| `num-rational` | 0.4.2 | MIT OR Apache-2.0 | https://github.com/rust-num/num-rational |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| `num_cpus` | 1.17.0 | MIT OR Apache-2.0 | https://github.com/seanmonstar/num_cpus |
| `num_enum` | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | https://github.com/illicitonion/num_enum |
| `num_enum_derive` | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | https://github.com/illicitonion/num_enum |
| `num_threads` | 0.1.8 | MIT OR Apache-2.0 | https://github.com/jhpratt/num_threads |
| `objc` | 0.2.7 | MIT | http://github.com/SSheldon/rust-objc |
| `objc2` | 0.6.5 | MIT | https://github.com/madsmtm/objc2 |
| `objc2-app-kit` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-foundation` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-graphics` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-text` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-video` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-encode` | 4.1.0 | MIT | https://github.com/madsmtm/objc2 |
| `objc2-foundation` | 0.3.2 | MIT | https://github.com/madsmtm/objc2 |
| `objc2-io-surface` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-metal` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-quartz-core` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `object` | 0.40.0 | Apache-2.0 OR MIT | https://github.com/gimli-rs/object |
| `ocb3` | 0.2.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs |
| `ohos-deviceinfo` | 0.1.0 | Apache-2.0 | https://github.com/openharmony-rs/ohos-deviceinfo |
| `ohos-deviceinfo-sys` | 0.1.8 | Apache-2.0 | https://github.com/openharmony-rs/ohos-sys |
| `ohos-media-sys` | 0.1.2 | Apache-2.0 | https://github.com/openharmony-rs/ohos-sys |
| `ohos-sys-opaque-types` | 0.1.12 | Apache-2.0 | https://github.com/openharmony-rs/ohos-sys |
| `ohos-window-sys` | 0.1.8 | Apache-2.0 | https://github.com/openharmony-rs/ohos-sys |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| `once_cell_polyfill` | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/once_cell_polyfill |
| `openssl-probe` | 0.2.2 | MIT OR Apache-2.0 | https://github.com/rustls/openssl-probe |
| `ordered-channel` | 1.2.0 | MIT OR Apache-2.0 | https://gitlab.com/kornelski/ordered-channel |
| `ownership` | 0.3.0 | MIT | https://github.com/nekitdev/ownership |
| `p256` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `p384` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `p521` | 0.14.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `password-hash` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `paste` | 1.0.15 | MIT OR Apache-2.0 | https://github.com/dtolnay/paste |
| `pastey` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/as1100k/pastey |
| `pbkdf2` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/password-hashes |
| `peek-poke` | 0.3.0 | MIT OR Apache-2.0 | https://github.com/servo/webrender |
| `peek-poke-derive` | 0.3.0 | MIT OR Apache-2.0 | https://github.com/servo/webrender |
| `pem-rfc7468` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `peniko` | 0.6.1 | Apache-2.0 OR MIT | https://github.com/linebender/peniko |
| `percent-encoding` | 2.3.2 | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `petgraph` | 0.8.3 | MIT OR Apache-2.0 | https://github.com/petgraph/petgraph |
| `phc` | 0.6.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `phf` | 0.14.0 | MIT | https://github.com/rust-phf/rust-phf |
| `phf_codegen` | 0.14.0 | MIT | https://github.com/rust-phf/rust-phf |
| `phf_generator` | 0.14.0 | MIT | https://github.com/rust-phf/rust-phf |
| `phf_macros` | 0.14.0 | MIT | https://github.com/rust-phf/rust-phf |
| `phf_shared` | 0.14.0 | MIT | https://github.com/rust-phf/rust-phf |
| `pico-args` | 0.5.0 | MIT | https://github.com/RazrFalcon/pico-args |
| `pin-project` | 1.2.0 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project |
| `pin-project-internal` | 1.2.0 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite |
| `pkcs1` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `pkcs8` | 0.11.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `pkg-config` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| `plane-split` | 0.18.0 | MPL-2.0 | https://github.com/servo/plane-split |
| `png` | 0.18.1 | MIT OR Apache-2.0 | https://github.com/image-rs/image-png |
| `poly1305` | 0.9.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes |
| `polycool` | 0.4.0 | MIT OR Apache-2.0 | https://github.com/linebender/kurbo |
| `polyval` | 0.7.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes |
| `portable-atomic` | 1.15.0 | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic |
| `portable-atomic-util` | 0.2.8 | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic-util |
| `postcard` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/jamesmunns/postcard |
| `potential_utf` | 0.1.6 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `powerfmt` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/jhpratt/powerfmt |
| `ppv-lite86` | 0.2.21 | MIT OR Apache-2.0 | https://github.com/cryptocorrosion/cryptocorrosion |
| `precomputed-hash` | 0.1.1 | MIT | https://github.com/emilio/precomputed-hash |
| `prettyplease` | 0.2.37 | MIT OR Apache-2.0 | https://github.com/dtolnay/prettyplease |
| `primal-check` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/huonw/primal |
| `primefield` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `primeorder` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `proc-macro-crate` | 3.5.0 | MIT OR Apache-2.0 | https://github.com/bkchr/proc-macro-crate |
| `proc-macro2` | 1.0.113 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| `profiling` | 1.0.18 | MIT OR Apache-2.0 | https://github.com/aclysma/profiling |
| `profiling-procmacros` | 1.0.18 | MIT OR Apache-2.0 | https://github.com/aclysma/profiling |
| `pxfm` | 0.2.4 | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/pxfm |
| `quick-error` | 2.0.1 | MIT OR Apache-2.0 | http://github.com/tailhook/quick-error |
| `quick_cache` | 0.7.0 | MIT | https://github.com/arthurprs/quick-cache |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| `r-efi` | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| `rand` | 0.10.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand` | 0.8.8 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_chacha` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 | https://github.com/rust-random/rand_core |
| `rand_core` | 0.6.4 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_core` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rav1e` | 0.8.1 | BSD-2-Clause | https://github.com/xiph/rav1e/ |
| `ravif` | 0.13.0 | BSD-3-Clause | https://github.com/kornelski/cavif-rs |
| `raw-window-handle` | 0.6.2 | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/raw-window-handle |
| `rawpointer` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/bluss/rawpointer/ |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| `rayon-core` | 1.13.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| `read-fonts` | 0.41.0 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| `read-fonts` | 0.46.0 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| `realfft` | 3.5.1 | MIT | https://github.com/HEnquist/realfft |
| `redox_syscall` | 0.5.18 | MIT | https://gitlab.redox-os.org/redox-os/syscall |
| `ref-cast` | 1.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/ref-cast |
| `ref-cast-impl` | 1.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/ref-cast |
| `regex` | 1.13.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-lite` | 0.1.9 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `resvg` | 0.50.0 | Apache-2.0 OR MIT | https://github.com/linebender/resvg |
| `rfc6979` | 0.6.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures |
| `rgb` | 0.8.53 | MIT | https://github.com/kornelski/rust-rgb |
| `ring` | 0.17.14 | Apache-2.0 AND ISC | https://github.com/briansmith/ring |
| `roxmltree` | 0.21.3 | MIT OR Apache-2.0 | https://github.com/RazrFalcon/roxmltree |
| `rsa` | 0.10.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/RSA |
| `rsqlite-vfs` | 0.1.1 | MIT | crates.io |
| `rtsan-standalone` | 0.3.0 | Apache-2.0 | https://github.com/realtime-sanitizer/rtsan-standalone-rs |
| `rtsan-standalone-macros` | 0.3.0 | Apache-2.0 | https://github.com/realtime-sanitizer/rtsan-standalone-rs |
| `rtsan-standalone-sys` | 0.3.0 | Apache-2.0 | https://github.com/realtime-sanitizer/rtsan-standalone-rs |
| `ruopus` | 0.2.0 | MIT | https://github.com/jmg049/ruopus |
| `rusqlite` | 0.38.0 | MIT | https://github.com/rusqlite/rusqlite |
| `rustc-demangle` | 0.1.28 | MIT OR Apache-2.0 | https://github.com/rust-lang/rustc-demangle |
| `rustc-hash` | 2.1.5 | Apache-2.0 OR MIT | https://github.com/rust-lang/rustc-hash |
| `rustc_version` | 0.4.1 | MIT OR Apache-2.0 | https://github.com/djc/rustc-version-rs |
| `rustfft` | 6.4.1 | MIT OR Apache-2.0 | https://github.com/ejmahler/RustFFT |
| `rustix` | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| `rustls` | 0.23.49 | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls |
| `rustls-native-certs` | 0.8.5 | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls-native-certs |
| `rustls-pki-types` | 1.16.0 | MIT OR Apache-2.0 | https://github.com/rustls/pki-types |
| `rustls-platform-verifier` | 0.7.1 | MIT OR Apache-2.0 | https://github.com/rustls/rustls-platform-verifier |
| `rustls-platform-verifier-android` | 0.2.0 | MIT OR Apache-2.0 | https://github.com/rustls/rustls-platform-verifier |
| `rustls-webpki` | 0.103.17 | ISC | https://github.com/rustls/webpki |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion |
| `rusty_vp9` | 0.4.0 | Apache-2.0 | https://github.com/Remade-With-Rust/remade_ffmpeg_rs |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 | https://github.com/dtolnay/ryu |
| `same-file` | 1.0.6 | Unlicense OR MIT | https://github.com/BurntSushi/same-file |
| `schannel` | 0.1.31 | MIT | https://github.com/steffengy/schannel-rs |
| `schemars` | 0.9.0 | MIT | https://github.com/GREsau/schemars |
| `schemars` | 1.2.3 | MIT | https://github.com/GREsau/schemars |
| `scoped-tls` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/alexcrichton/scoped-tls |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| `sea-query` | 1.0.2 | MIT OR Apache-2.0 | https://github.com/SeaQL/sea-query |
| `sea-query-derive` | 1.0.0 | MIT OR Apache-2.0 | https://github.com/SeaQL/sea-query |
| `sea-query-rusqlite` | 0.8.0 | MIT OR Apache-2.0 | https://github.com/SeaQL/sea-query |
| `sec1` | 0.8.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `security-framework` | 3.7.0 | MIT OR Apache-2.0 | https://github.com/kornelski/rust-security-framework |
| `security-framework-sys` | 2.17.0 | MIT OR Apache-2.0 | https://github.com/kornelski/rust-security-framework |
| `selectors` | 0.43.0 | MPL-2.0 | https://github.com/servo/stylo |
| `semver` | 1.0.28 | MIT OR Apache-2.0 | https://github.com/dtolnay/semver |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_bytes` | 0.11.19 | MIT OR Apache-2.0 | https://github.com/serde-rs/bytes |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| `serde_spanned` | 1.1.3 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `serde_urlencoded` | 0.7.1 | MIT OR Apache-2.0 | https://github.com/nox/serde_urlencoded |
| `serde_with` | 3.25.0 | MIT OR Apache-2.0 | https://github.com/jonasbb/serde_with/ |
| `serde_with_macros` | 3.25.0 | MIT OR Apache-2.0 | https://github.com/jonasbb/serde_with/ |
| `serdect` | 0.4.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `servo` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-allocator` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-background-hang-monitor` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-background-hang-monitor-api` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-base` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-canvas` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-canvas-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-config` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-config-macro` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-constellation` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-constellation-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-default-resources` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-deny-public-fields` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-dom-struct` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-embedder-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-fonts` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-fonts-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-geometry` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-hyper-serde` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/servo/servo |
| `servo-jstraceable-derive` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-layout` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-layout-api` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-malloc-size-of` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/servo/servo |
| `servo-media` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-audio` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-derive` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-dummy` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-ohos` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-player` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-streams` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-thread` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-media-webrtc` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-metrics` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-net` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-net-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-paint` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-paint-api` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-pixels` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-profile` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-profile-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-script` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-script-bindings` | 0.9.0 | MPL-2.0 AND BSD-3-Clause | https://github.com/servo/servo |
| `servo-script-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-script-webcrypto` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-storage` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-storage-traits` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-timers` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-tracing` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-url` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-wakelock` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-webvtt` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-webxr-api` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo-xpath` | 0.9.0 | MPL-2.0 | https://github.com/servo/servo |
| `servo_arc` | 0.6.0 | MIT OR Apache-2.0 | https://github.com/servo/stylo |
| `sha1` | 0.10.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `sha1` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `sha1_smol` | 1.0.1 | BSD-3-Clause | https://github.com/mitsuhiko/sha1-smol |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `sha3` | 0.12.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `shake` | 0.1.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/XOFs |
| `shlex` | 1.3.0 | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| `signal-hook-registry` | 1.4.9 | MIT OR Apache-2.0 | https://github.com/vorner/signal-hook |
| `signature` | 3.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/traits |
| `simd-adler32` | 0.3.10 | MIT | https://github.com/mcountryman/simd-adler32 |
| `simd_cesu8` | 1.2.1 | Apache-2.0 OR MIT | https://github.com/seancroach/simd_cesu8 |
| `simd_helpers` | 0.1.1 | MIT | https://github.com/lu-zero/simd_helpers |
| `simdutf8` | 0.1.5 | MIT OR Apache-2.0 | https://github.com/rusticstuff/simdutf8 |
| `simplecss` | 0.2.2 | Apache-2.0 OR MIT | https://github.com/linebender/simplecss |
| `siphasher` | 1.0.6 | MIT OR Apache-2.0 | https://github.com/jedisct1/rust-siphash |
| `sirocco` | 0.4.3 | MIT OR Apache-2.0 | https://github.com/srijs/sirocco |
| `skrifa` | 0.44.0 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| `skrifa` | 0.49.0 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| `slab` | 0.4.12 | MIT | https://github.com/tokio-rs/slab |
| `slotmap` | 1.1.1 | Zlib | https://github.com/orlp/slotmap |
| `smallbitvec` | 2.6.1 | MIT OR Apache-2.0 | https://github.com/servo/smallbitvec |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec |
| `socket2` | 0.6.7 | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 |
| `spectrograms` | 2.3.0 | MIT | https://github.com/jmg049/Spectrograms |
| `speexdsp-resampler` | 0.1.0 | BSD-3-Clause | https://github.com/rust-av/speexdsp-rs |
| `spin` | 0.9.9 | MIT | https://github.com/mvdnes/spin-rs.git |
| `spki` | 0.8.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `sponge-cursor` | 0.1.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `sqlite-wasm-rs` | 0.5.5 | MIT | https://github.com/Spxg/sqlite-wasm-rs |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait |
| `static_assertions` | 1.1.0 | MIT OR Apache-2.0 | https://github.com/nvzqz/static-assertions-rs |
| `strck` | 1.0.0 | MIT | https://github.com/QnnOkabayashi/strck |
| `strength_reduce` | 0.2.4 | MIT OR Apache-2.0 | http://github.com/ejmahler/strength_reduce |
| `strict-num` | 0.1.1 | MIT | https://github.com/RazrFalcon/strict-num |
| `string-interner` | 0.19.0 | MIT OR Apache-2.0 | https://github.com/robbepop/string-interner |
| `string_cache` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/servo/string-cache |
| `string_cache_codegen` | 0.11.2 | MIT OR Apache-2.0 | https://github.com/servo/string-cache |
| `strsim` | 0.11.1 | MIT | https://github.com/rapidfuzz/strsim-rs |
| `strum` | 0.28.0 | MIT | https://github.com/Peternator7/strum |
| `strum_macros` | 0.28.0 | MIT | https://github.com/Peternator7/strum |
| `stylo` | 0.25.0 | MPL-2.0 | https://github.com/servo/stylo |
| `stylo_atoms` | 0.25.0 | MPL-2.0 | https://github.com/servo/stylo |
| `stylo_derive` | 0.25.0 | MPL-2.0 | https://github.com/servo/stylo |
| `stylo_dom` | 0.25.0 | MPL-2.0 | https://github.com/servo/stylo |
| `stylo_malloc_size_of` | 0.25.0 | MIT OR Apache-2.0 | https://github.com/servo/stylo |
| `stylo_static_prefs` | 0.25.0 | MPL-2.0 | https://github.com/servo/stylo |
| `stylo_traits` | 0.25.0 | MPL-2.0 | https://github.com/servo/stylo |
| `subtle` | 2.6.1 | BSD-3-Clause | https://github.com/dalek-cryptography/subtle |
| `surfman` | 0.14.0 | MIT OR Apache-2.0 OR MPL-2.0 | https://github.com/servo/surfman |
| `svg_fmt` | 0.4.5 | MIT OR Apache-2.0 | https://github.com/nical/rust_debug |
| `svgtypes` | 0.16.2 | Apache-2.0 OR MIT | https://github.com/linebender/svgtypes |
| `swapper` | 0.1.0 | MPL-2.0 | https://github.com/asajeffrey/swapper |
| `symphonia` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-bundle-flac` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-bundle-mp3` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-codec-pcm` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-codec-vorbis` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-common` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-core` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-format-isomp4` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-format-mkv` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-format-ogg` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-format-riff` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `symphonia-metadata` | 0.6.1 | MPL-2.0 | https://github.com/pdeljanov/Symphonia |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `syn` | 3.0.12 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `sync_wrapper` | 1.0.3 | Apache-2.0 | https://github.com/Actyx/sync_wrapper |
| `synstructure` | 0.13.2 | MIT | https://github.com/mystor/synstructure |
| `synstructure` | 0.14.0 | MIT | https://github.com/mystor/synstructure |
| `sys-locale` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/1Password/sys-locale |
| `taffy` | 0.16.1 | MIT | https://github.com/DioxusLabs/taffy |
| `tar` | 0.4.47 | MIT OR Apache-2.0 | https://github.com/composefs/tar-rs |
| `target-features` | 0.1.6 | MIT OR Apache-2.0 | https://github.com/calebzulawski/target-features |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | https://github.com/Stebalien/tempfile |
| `tendril` | 0.5.1 | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `thin-vec` | 0.2.21 | MIT OR Apache-2.0 | https://github.com/mozilla/thin-vec |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror` | 2.0.26 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | 2.0.26 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thread_local` | 1.1.10 | MIT OR Apache-2.0 | https://github.com/Amanieu/thread_local-rs |
| `time` | 0.3.55 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| `time-core` | 0.1.9 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| `time-macros` | 0.2.32 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| `tiny-skia` | 0.12.0 | BSD-3-Clause | https://github.com/linebender/tiny-skia |
| `tiny-skia-path` | 0.12.0 | BSD-3-Clause | https://github.com/linebender/tiny-skia/tree/master/path |
| `tinystr` | 0.8.5 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `tinyvec` | 1.13.3 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/tinyvec |
| `to_shmem` | 0.8.0 | MPL-2.0 | https://github.com/servo/stylo |
| `to_shmem_derive` | 0.3.0 | MPL-2.0 | https://github.com/servo/stylo |
| `tokio` | 1.55.1 | MIT | https://github.com/tokio-rs/tokio |
| `tokio-macros` | 2.7.2 | MIT | https://github.com/tokio-rs/tokio |
| `tokio-rustls` | 0.26.6 | MIT OR Apache-2.0 | https://github.com/rustls/tokio-rustls |
| `tokio-stream` | 0.1.19 | MIT | https://github.com/tokio-rs/tokio |
| `tokio-util` | 0.7.20 | MIT | https://github.com/tokio-rs/tokio |
| `toml` | 0.9.12+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml` | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_datetime` | 0.7.5+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_datetime` | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_edit` | 0.25.22+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_parser` | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_writer` | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `topological-sort` | 0.1.0 | MIT OR Apache-2.0 | https://github.com/gifnksm/topological-sort-rs |
| `tower` | 0.5.3 | MIT | https://github.com/tower-rs/tower |
| `tower-layer` | 0.3.3 | MIT | https://github.com/tower-rs/tower |
| `tower-service` | 0.3.3 | MIT | https://github.com/tower-rs/tower |
| `tracing` | 0.1.45 | MIT | https://github.com/tokio-rs/tracing |
| `tracing-core` | 0.1.37 | MIT | https://github.com/tokio-rs/tracing |
| `tracy-rs` | 0.1.2 | MPL-2.0 | crates.io |
| `trait-set` | 0.5.0 | MIT | https://github.com/popzxc/trait-set |
| `transpose` | 0.2.3 | MIT OR Apache-2.0 | https://github.com/ejmahler/transpose |
| `try-lock` | 0.2.5 | MIT | https://github.com/seanmonstar/try-lock |
| `tungstenite` | 0.30.0 | MIT OR Apache-2.0 | https://github.com/snapview/tungstenite-rs |
| `typenum` | 1.20.1 | MIT OR Apache-2.0 | https://github.com/paholg/typenum |
| `uluru` | 3.1.0 | MPL-2.0 | https://github.com/servo/uluru |
| `unic-char-property` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/open-i18n/rust-unic/ |
| `unic-char-range` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/open-i18n/rust-unic/ |
| `unic-common` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/open-i18n/rust-unic/ |
| `unic-ucd-ident` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/open-i18n/rust-unic/ |
| `unic-ucd-version` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/open-i18n/rust-unic/ |
| `unicase` | 2.10.0 | MIT OR Apache-2.0 | https://github.com/seanmonstar/unicase |
| `unicode-bidi` | 0.3.18 | MIT OR Apache-2.0 | https://github.com/servo/unicode-bidi |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| `unicode-properties` | 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/unicode-rs/unicode-properties |
| `unicode-script` | 0.5.9 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-script |
| `unicode-segmentation` | 1.14.0 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-segmentation |
| `unicode-vo` | 0.1.0 | MIT OR Apache-2.0 | https://github.com/RazrFalcon/unicode-vo |
| `unicode-width` | 0.2.3 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width |
| `unicode_categories` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/swgillespie/unicode-categories |
| `universal-hash` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `untrusted` | 0.9.0 | ISC | https://github.com/briansmith/untrusted |
| `url` | 2.5.9 | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `urlpattern` | 0.3.0 | MIT | https://github.com/denoland/rust-urlpattern |
| `usvg` | 0.50.0 | Apache-2.0 OR MIT | https://github.com/linebender/resvg |
| `utf16_iter` | 1.1.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/utf16_iter |
| `utf8_iter` | 1.1.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/utf8_iter |
| `utf8parse` | 0.2.2 | Apache-2.0 OR MIT | https://github.com/alacritty/vte |
| `utf_types` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/utf_types |
| `uuid` | 1.30.0 | Apache-2.0 OR MIT | https://github.com/uuid-rs/uuid |
| `v_frame` | 0.3.9 | BSD-2-Clause | https://github.com/rust-av/v_frame |
| `vcpkg` | 0.2.15 | MIT OR Apache-2.0 | https://github.com/mcgoo/vcpkg-rs |
| `vello_common` | 0.2.0 | Apache-2.0 OR MIT | https://github.com/linebender/vello |
| `vello_cpu` | 0.2.0 | Apache-2.0 OR MIT | https://github.com/linebender/vello |
| `version_check` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/SergioBenitez/version_check |
| `void` | 1.0.2 | MIT | https://github.com/reem/rust-void.git |
| `walkdir` | 2.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/walkdir |
| `want` | 0.3.2 | MIT | https://github.com/seanmonstar/want |
| `warp` | 0.4.4 | MIT | https://github.com/seanmonstar/warp |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi |
| `wasip2` | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs |
| `wasm-bindgen` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen |
| `wasm-bindgen-macro` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro |
| `wasm-bindgen-macro-support` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support |
| `wasm-bindgen-shared` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared |
| `wasm-encoder` | 0.264.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasm-tools/tree/main/crates/wasm-encoder |
| `wasmi` | 2.0.6 | MIT OR Apache-2.0 | https://github.com/wasmi-labs/wasmi |
| `wasmi_collections` | 2.0.6 | MIT OR Apache-2.0 | https://github.com/wasmi-labs/wasmi |
| `wasmi_core` | 2.0.6 | MIT OR Apache-2.0 | https://github.com/wasmi-labs/wasmi |
| `wasmi_ir` | 2.0.6 | MIT OR Apache-2.0 | https://github.com/wasmi-labs/wasmi |
| `wasmparser` | 0.228.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasm-tools/tree/main/crates/wasmparser |
| `wasmparser` | 0.264.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasm-tools/tree/main/crates/wasmparser |
| `wast` | 264.0.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasm-tools/tree/main/crates/wast |
| `wat` | 1.264.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasm-tools/tree/main/crates/wat |
| `wayland-sys` | 0.31.11 | MIT | https://github.com/smithay/wayland-rs |
| `web-sys` | 0.3.108 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys |
| `web_atoms` | 0.3.0 | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `webdriver` | 0.54.0 | MPL-2.0 | https://hg.mozilla.org/mozilla-central/file/tip/testing/webdriver |
| `webpki-root-certs` | 1.0.12 | CDLA-Permissive-2.0 | https://github.com/rustls/webpki-roots |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 | https://github.com/rustls/webpki-roots |
| `webrender` | 0.70.1 | MPL-2.0 | https://github.com/servo/webrender |
| `webrender_api` | 0.70.0 | MPL-2.0 | https://github.com/servo/webrender |
| `webrender_build` | 0.70.0 | MPL-2.0 | https://github.com/servo/webrender |
| `weezl` | 0.1.12 | MIT OR Apache-2.0 | https://github.com/image-rs/weezl |
| `winapi` | 0.3.9 | MIT OR Apache-2.0 | https://github.com/retep998/winapi-rs |
| `winapi-i686-pc-windows-gnu` | 0.4.0 | MIT OR Apache-2.0 | https://github.com/retep998/winapi-rs |
| `winapi-util` | 0.1.11 | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util |
| `winapi-x86_64-pc-windows-gnu` | 0.4.0 | MIT OR Apache-2.0 | https://github.com/retep998/winapi-rs |
| `windows` | 0.62.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-collections` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-core` | 0.62.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-future` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-implement` | 0.60.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-interface` | 0.59.3 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | 0.100.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-numerics` | 0.3.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-result` | 0.4.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-strings` | 0.5.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-threading` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `winnow` | 0.7.15 | MIT | https://github.com/winnow-rs/winnow |
| `winnow` | 1.0.5 | MIT | https://github.com/winnow-rs/winnow |
| `wio` | 0.2.2 | MIT OR Apache-2.0 | https://github.com/retep998/wio-rs |
| `wit-bindgen` | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen |
| `wnaf` | 0.14.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves |
| `wr_glyph_rasterizer` | 0.70.1 | MPL-2.0 | crates.io |
| `wr_malloc_size_of` | 0.2.2 | MIT OR Apache-2.0 | crates.io |
| `write16` | 1.0.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/write16 |
| `writeable` | 0.6.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `wuff` | 0.2.10 | MIT | https://github.com/nicoburns/wuff |
| `wuff-capi` | 0.2.0 | MIT | https://github.com/nicoburns/wuff |
| `x-wing` | 0.1.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/KEMs/tree/master/x-wing |
| `x11-dl` | 2.21.0 | MIT | https://github.com/AltF02/x11-rs.git |
| `x25519-dalek` | 3.0.0 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/x25519-dalek |
| `x448` | 0.14.0-pre.12 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves/tree/master/x448 |
| `xattr` | 1.7.0 | MIT OR Apache-2.0 | https://github.com/Stebalien/xattr |
| `xml` | 1.4.0 | MIT | https://github.com/kornelski/xml-rs |
| `xml-rs` | 0.8.29 | MIT | https://github.com/kornelski/xml-rs |
| `xml5ever` | 0.40.0 | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `xmlwriter` | 0.1.0 | MIT | https://github.com/RazrFalcon/xmlwriter |
| `y4m` | 0.8.0 | MIT | https://github.com/image-rs/y4m.git |
| `yeslogic-fontconfig-sys` | 6.0.2 | MIT | https://github.com/yeslogic/fontconfig-rs |
| `yoke` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `yoke-derive` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `yuv` | 0.8.23 | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/yuvutils-rs |
| `zeitstempel` | 0.2.2 | MPL-2.0 | https://github.com/badboy/zeitstempel |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy |
| `zerocopy-derive` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy |
| `zerofrom` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `zeroize_derive` | 1.5.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `zerotrie` | 0.2.5 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerovec` | 0.11.9 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerovec-derive` | 0.11.7 | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zlib-rs` | 0.6.10 | Zlib | https://github.com/trifectatechfoundation/zlib-rs |
| `zmij` | 1.0.23 | MIT | https://github.com/dtolnay/zmij |
| `zstd` | 0.14.6 | BSD-3-Clause | https://github.com/gyscos/zstd-rs |
| `zstd-safe` | 8.5.0 | BSD-3-Clause | https://github.com/gyscos/zstd-rs |
| `zstd-sys` | 2.2.1+zstd.1.6.0 | BSD-3-Clause AND BSD-2-Clause | https://github.com/gyscos/zstd-rs |
| `zune-core` | 0.5.6 | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image |
| `zune-inflate` | 0.2.56 | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-inflate |
| `zune-jpeg` | 0.5.19 | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |
