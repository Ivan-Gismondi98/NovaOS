# Modelli linguistici

`intelligence/nova-model-runner` è il programma isolato che esegue i modelli linguistici. I motivi sono nella [decisione 0342](../docs/decisions/0342-ai-locale.md). Verificato il 30 dicembre 2026.

## Modello

Nel repository e in NOVA OS non c'è alcun modello. Quello delle prove è minuscolo e lo crea il programma stesso.

`cargo nova model` scarica un modello di sviluppo e ne prepara il pacchetto, per il solo computer su cui si lavora:

| Dato | Valore |
|---|---|
| Nome | Qwen3 1.7B, ridotto a 4 bit (Q4_K_M) |
| Autore | Alibaba Cloud (gruppo Qwen); riduzione di Unsloth |
| Fonte dei pesi | https://huggingface.co/unsloth/Qwen3-1.7B-GGUF, versione `d7f544eead698dbd1f15126ef60b45a1e1933222` |
| Fonte del vocabolario e della licenza | https://huggingface.co/Qwen/Qwen3-1.7B, versione `70d244cc86ccca08cf5af4e1e306ecf908b1ad5e` |
| Licenza | Apache-2.0. Il testo è nel pacchetto |
| Modifiche locali | Nessuna |

Il modello definitivo e la fonte da cui lo scaricherà chi usa NOVA OS sono decisioni aperte. L'autore non elenca tutti i testi usati per addestrarlo.

## Librerie

Arrivano da crates.io, senza modifiche; versioni e impronte sono in `intelligence/nova-model-runner/Cargo.lock`. Nessuna contiene codice C nel programma per NOVA OS. Quelle per altri sistemi compaiono nell'elenco ma non vengono compilate.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `ahash` | 0.8.17 | MIT OR Apache-2.0 | https://github.com/tkaitchuck/ahash | Tramite le librerie principali |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick | Tramite le librerie principali |
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 | https://github.com/zakarumych/allocator-api2 | Tramite le librerie principali |
| `base64` | 0.13.1 | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 | Tramite le librerie principali |
| `bit-set` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-set | Tramite le librerie principali |
| `bit-vec` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec | Tramite le librerie principali |
| `bitflags` | 2.13.3 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Tramite le librerie principali |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo | Tramite le librerie principali |
| `bytemuck_derive` | 1.12.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck | Solo compilazione |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck | Tramite le librerie principali |
| `byteorder` | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder | Tramite le librerie principali |
| `candle-core` | 0.11.1 | MIT OR Apache-2.0 | https://github.com/huggingface/candle | Formato GGUF e calcoli del modello |
| `candle-nn` | 0.11.1 | MIT OR Apache-2.0 | https://github.com/huggingface/candle | Parti di rete neurale comuni |
| `castaway` | 0.2.4 | MIT | https://github.com/sagebind/castaway | Tramite le librerie principali |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if | Tramite le librerie principali |
| `compact_str` | 0.9.1 | MIT | https://github.com/ParkMyCar/compact_str | Tramite le librerie principali |
| `constant_time_eq` | 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://codeberg.org/cesarb/constant_time_eq | Tramite le librerie principali |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast | Tramite le librerie principali |
| `crossbeam-deque` | 0.8.8 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam | Tramite le librerie principali |
| `crossbeam-epoch` | 0.9.21 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam | Tramite le librerie principali |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam | Tramite le librerie principali |
| `crunchy` | 0.2.4 | MIT | https://github.com/eira-fransham/crunchy | Tramite le librerie principali |
| `daachorse` | 3.0.3 | MIT OR Apache-2.0 | https://github.com/daac-tools/daachorse | Tramite le librerie principali |
| `darling_core` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Tramite le librerie principali |
| `darling_macro` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `darling` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Tramite le librerie principali |
| `dary_heap` | 0.3.9 | MIT OR Apache-2.0 | https://github.com/hanmertens/dary_heap | Tramite le librerie principali |
| `derive_builder_core` | 0.20.2 | MIT OR Apache-2.0 | https://github.com/colin-kiegel/rust-derive-builder | Tramite le librerie principali |
| `derive_builder_macro` | 0.20.2 | MIT OR Apache-2.0 | https://github.com/colin-kiegel/rust-derive-builder | Solo compilazione |
| `derive_builder` | 0.20.2 | MIT OR Apache-2.0 | https://github.com/colin-kiegel/rust-derive-builder | Tramite le librerie principali |
| `dlmalloc` | 0.2.14 | MIT OR Apache-2.0 | https://github.com/alexcrichton/dlmalloc-rs | Tramite le librerie principali |
| `dyn-stack-macros` | 0.1.3 | MIT | https://github.com/kitegi/dynstack/ | Solo compilazione |
| `dyn-stack` | 0.13.2 | MIT | https://codeberg.org/sarah-quinones/dyn-stack | Tramite le librerie principali |
| `either` | 1.19.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/either | Tramite le librerie principali |
| `enum-as-inner` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/bluejekyll/enum-as-inner | Solo compilazione |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent | Tramite le librerie principali |
| `errno` | 0.3.15 | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno | Tramite le librerie principali |
| `esaxx-rs` | 0.1.10 | Apache-2.0 | https://github.com/Narsil/esaxx-rs | Tramite le librerie principali |
| `fancy-regex` | 0.17.0 | MIT | https://github.com/fancy-regex/fancy-regex | Tramite le librerie principali |
| `fastrand` | 2.5.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand | Tramite le librerie principali |
| `float8` | 0.7.0 | MIT | https://github.com/EricLBuehler/float8 | Tramite le librerie principali |
| `fnv` | 1.0.7 | Apache-2.0 OR MIT | https://github.com/servo/rust-fnv | Tramite le librerie principali |
| `foldhash` | 0.2.0 | Zlib | https://github.com/orlp/foldhash | Tramite le librerie principali |
| `gemm-c32` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `gemm-c64` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `gemm-common` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `gemm-f16` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `gemm-f32` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `gemm-f64` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `gemm` | 0.19.0 | MIT | https://github.com/sarah-ek/gemm/ | Tramite le librerie principali |
| `getrandom` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom | Tramite le librerie principali |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom | Tramite le librerie principali |
| `half` | 2.7.1 | MIT OR Apache-2.0 | https://github.com/VoidStarKat/half-rs | Tramite le librerie principali |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown | Tramite le librerie principali |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown | Tramite le librerie principali |
| `heck` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck | Tramite le librerie principali |
| `hermit-abi` | 0.5.3 | MIT OR Apache-2.0 | https://github.com/hermit-os/hermit-rs | Tramite le librerie principali |
| `ident_case` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/TedDriggs/ident_case | Tramite le librerie principali |
| `indexmap` | 2.15.0 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap | Tramite le librerie principali |
| `itertools` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools | Tramite le librerie principali |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa | Tramite le librerie principali |
| `js-sys` | 0.3.108 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys | Tramite le librerie principali |
| `libc` | 0.2.192 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | Tramite le librerie principali |
| `libm` | 0.2.16 | MIT | https://github.com/rust-lang/compiler-builtins | Tramite le librerie principali |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys | Tramite le librerie principali |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Tramite le librerie principali |
| `log` | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log | Tramite le librerie principali |
| `macro_rules_attribute-proc_macro` | 0.2.3 | Apache-2.0 OR MIT OR Zlib | https://github.com/danielhenrymantilla/macro_rules_attribute-rs | Solo compilazione |
| `macro_rules_attribute` | 0.2.3 | Apache-2.0 OR MIT OR Zlib | https://github.com/danielhenrymantilla/macro_rules_attribute-rs | Tramite le librerie principali |
| `memchr` | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr | Tramite le librerie principali |
| `memmap2` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/RazrFalcon/memmap2-rs | Tramite le librerie principali |
| `minimal-lexical` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/Alexhuszagh/minimal-lexical | Tramite le librerie principali |
| `monostate-impl` | 0.1.18 | MIT OR Apache-2.0 | https://github.com/dtolnay/monostate | Solo compilazione |
| `monostate` | 0.1.18 | MIT OR Apache-2.0 | https://github.com/dtolnay/monostate | Tramite le librerie principali |
| `nix` | 0.32.0 | MIT | https://github.com/nix-rust/nix | Tramite le librerie principali |
| `nom` | 7.1.3 | MIT | https://github.com/Geal/nom | Tramite le librerie principali |
| `num-complex` | 0.4.6 | MIT OR Apache-2.0 | https://github.com/rust-num/num-complex | Tramite le librerie principali |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits | Tramite le librerie principali |
| `num_cpus` | 1.17.0 | MIT OR Apache-2.0 | https://github.com/seanmonstar/num_cpus | Tramite le librerie principali |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell | Tramite le librerie principali |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Tramite le librerie principali |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Tramite le librerie principali |
| `paste` | 1.0.15 | MIT OR Apache-2.0 | https://github.com/dtolnay/paste | Solo compilazione |
| `pastey` | 0.2.4 | MIT OR Apache-2.0 | https://github.com/as1100k/pastey | Solo compilazione |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite | Tramite le librerie principali |
| `ppv-lite86` | 0.2.21 | MIT OR Apache-2.0 | https://github.com/cryptocorrosion/cryptocorrosion | Tramite le librerie principali |
| `proc-macro2` | 1.0.113 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 | Tramite le librerie principali |
| `pulp-wasm-simd-flag` | 0.1.1 | MIT | https://github.com/sarah-quinones/pulp/ | Tramite le librerie principali |
| `pulp` | 0.22.3 | MIT | https://github.com/sarah-quinones/pulp/ | Tramite le librerie principali |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote | Tramite le librerie principali |
| `r-efi` | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi | Tramite le librerie principali |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi | Tramite le librerie principali |
| `rand_chacha` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Tramite le librerie principali |
| `rand_core` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Tramite le librerie principali |
| `rand_distr` | 0.5.1 | MIT OR Apache-2.0 | https://github.com/rust-random/rand_distr | Tramite le librerie principali |
| `rand` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Tramite le librerie principali |
| `raw-cpuid` | 11.6.0 | MIT | https://github.com/gz/rust-cpuid | Tramite le librerie principali |
| `rayon-cond` | 0.4.0 | Apache-2.0 OR MIT | https://github.com/cuviper/rayon-cond | Tramite le librerie principali |
| `rayon-core` | 1.13.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon | Tramite le librerie principali |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon | Tramite le librerie principali |
| `reborrow` | 0.5.5 | MIT | https://github.com/sarah-ek/reborrow/ | Tramite le librerie principali |
| `redox_syscall` | 0.5.18 | MIT | https://gitlab.redox-os.org/redox-os/syscall | Tramite le librerie principali |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Tramite le librerie principali |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Tramite le librerie principali |
| `regex` | 1.13.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Tramite le librerie principali |
| `rustix` | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix | Tramite le librerie principali |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion | Solo compilazione |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 | https://github.com/dtolnay/ryu | Tramite le librerie principali |
| `safetensors` | 0.8.0 | Apache-2.0 | https://github.com/huggingface/safetensors | Tramite le librerie principali |
| `same-file` | 1.0.6 | Unlicense OR MIT | https://github.com/BurntSushi/same-file | Tramite le librerie principali |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard | Tramite le librerie principali |
| `seq-macro` | 0.3.6 | MIT OR Apache-2.0 | https://github.com/dtolnay/seq-macro | Solo compilazione |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Tramite le librerie principali |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Solo compilazione |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json | Tramite le librerie principali |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Tramite le librerie principali |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec | Tramite le librerie principali |
| `spm_precompiled` | 0.1.4 | Apache-2.0 | https://github.com/huggingface/spm_precompiled | Tramite le librerie principali |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait | Tramite le librerie principali |
| `static_assertions` | 1.1.0 | MIT OR Apache-2.0 | https://github.com/nvzqz/static-assertions-rs | Tramite le librerie principali |
| `strsim` | 0.11.1 | MIT | https://github.com/rapidfuzz/strsim-rs | Tramite le librerie principali |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Tramite le librerie principali |
| `syn` | 3.0.12 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Tramite le librerie principali |
| `synstructure` | 0.14.0 | MIT | https://github.com/mystor/synstructure | Tramite le librerie principali |
| `sysctl` | 0.6.0 | MIT | https://github.com/johalun/sysctl-rs | Tramite le librerie principali |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | https://github.com/Stebalien/tempfile | Tramite le librerie principali |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `thiserror-impl` | 2.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Tramite le librerie principali |
| `thiserror` | 2.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Tramite le librerie principali |
| `tokenizers` | 0.23.2 | Apache-2.0 | https://github.com/huggingface/tokenizers | Dal testo ai numeri che il modello riceve |
| `tokio` | 1.55.1 | MIT | https://github.com/tokio-rs/tokio | Tramite le librerie principali |
| `typed-path` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/chipsenkbeil/typed-path | Tramite le librerie principali |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident | Tramite le librerie principali |
| `unicode-normalization-alignments` | 0.1.12 | MIT OR Apache-2.0 | https://github.com/n1t0/unicode-normalization | Tramite le librerie principali |
| `unicode-segmentation` | 1.14.0 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-segmentation | Tramite le librerie principali |
| `unicode_categories` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/swgillespie/unicode-categories | Tramite le librerie principali |
| `walkdir` | 2.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/walkdir | Tramite le librerie principali |
| `wasip2` | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs | Tramite le librerie principali |
| `wasm-bindgen-macro-support` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support | Tramite le librerie principali |
| `wasm-bindgen-macro` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro | Solo compilazione |
| `wasm-bindgen-shared` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared | Tramite le librerie principali |
| `wasm-bindgen` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen | Tramite le librerie principali |
| `winapi-util` | 0.1.11 | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util | Tramite le librerie principali |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Tramite le librerie principali |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Tramite le librerie principali |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Tramite le librerie principali |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Tramite le librerie principali |
| `wit-bindgen` | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen | Tramite le librerie principali |
| `yoke-derive` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
| `yoke` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Tramite le librerie principali |
| `zerocopy-derive` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Solo compilazione |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Tramite le librerie principali |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
| `zerofrom` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Tramite le librerie principali |
| `zeroize_derive` | 1.5.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils | Solo compilazione |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils | Tramite le librerie principali |
| `zip` | 9.10.1 | MIT | https://github.com/zip-rs/zip2 | Tramite le librerie principali |
| `zmij` | 1.0.23 | MIT | https://github.com/dtolnay/zmij | Tramite le librerie principali |
