# Voce naturale

`voice/nova-natural-voice` è il programma con cui il lettore dello schermo parla con la voce Giovanni. È separato da eSpeak NG e non ne contiene codice. I motivi sono nella [decisione 0265](../docs/decisions/0265-voce-naturale.md). Verificato il 28 dicembre 2026.

## Modello e voce

| Dato | Valore |
|---|---|
| Nome | Pocket TTS, italiano, voce `giovanni` |
| Autore | Kyutai |
| Fonte | https://huggingface.co/kyutai/pocket-tts-without-voice-cloning, versione `0fc18535ef60b43603130f82832a2b6dbbe6b04b` |
| Licenza | CC BY 4.0: si può usare, modificare e distribuire, anche a pagamento, indicando autore, licenza e modifiche |
| Modifiche locali | Pesi principali ridotti a 8 bit, parti non usate tolte, voce unita al modello |
| Dove si trova | Nel volume del sistema, `voce/giovanni`, con il testo di [ATTRIBUZIONE.txt](../voice/nova-natural-voice/ATTRIBUZIONE.txt). Nel repository ci sono solo indirizzi e impronte |

Kyutai non dichiara tutte le registrazioni usate per addestrare il modello. Prima di distribuire NOVA OS conviene chiederglielo. Vieta inoltre di usarlo per imitare qualcuno senza consenso: NOVA OS non contiene la parte che lo permetterebbe.

## Librerie

Arrivano da crates.io, senza modifiche; versioni e impronte sono in `voice/nova-natural-voice/Cargo.lock`. Nessuna contiene codice C nel programma per NOVA OS. Quelle per altri sistemi compaiono nell'elenco ma non vengono compilate.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `ahash` | 0.8.17 | MIT OR Apache-2.0 | https://github.com/tkaitchuck/ahash | Tramite `ptts` |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick | Tramite `ptts` |
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 | https://github.com/zakarumych/allocator-api2 | Tramite `ptts` |
| `autocfg` | 1.5.2 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg | Tramite `ptts` |
| `base64` | 0.13.1 | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 | Tramite `ptts` |
| `bit-set` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-set | Tramite `ptts` |
| `bit-vec` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec | Tramite `ptts` |
| `bitflags` | 1.3.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Tramite `ptts` |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Tramite `ptts` |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo | Tramite `ptts` |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck | Tramite `ptts` |
| `bytemuck_derive` | 1.12.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck | Solo compilazione |
| `byteorder` | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder | Tramite `ptts` |
| `castaway` | 0.2.4 | MIT | https://github.com/sagebind/castaway | Tramite `ptts` |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if | Tramite `ptts` |
| `compact_str` | 0.9.1 | MIT | https://github.com/ParkMyCar/compact_str | Tramite `ptts` |
| `crossbeam-deque` | 0.8.8 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam | Tramite `ptts` |
| `crossbeam-epoch` | 0.9.21 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam | Tramite `ptts` |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam | Tramite `ptts` |
| `crunchy` | 0.2.4 | MIT | https://github.com/eira-fransham/crunchy | Tramite `ptts` |
| `daachorse` | 3.0.3 | MIT OR Apache-2.0 | https://github.com/daac-tools/daachorse | Tramite `ptts` |
| `darling` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Tramite `ptts` |
| `darling_core` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Tramite `ptts` |
| `darling_macro` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `dary_heap` | 0.3.9 | MIT OR Apache-2.0 | https://github.com/hanmertens/dary_heap | Tramite `ptts` |
| `dasp_frame` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/rustaudio/dasp.git | Tramite `ptts` |
| `dasp_sample` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/rustaudio/sample.git | Tramite `ptts` |
| `derive_builder` | 0.20.2 | MIT OR Apache-2.0 | https://github.com/colin-kiegel/rust-derive-builder | Tramite `ptts` |
| `derive_builder_core` | 0.20.2 | MIT OR Apache-2.0 | https://github.com/colin-kiegel/rust-derive-builder | Tramite `ptts` |
| `derive_builder_macro` | 0.20.2 | MIT OR Apache-2.0 | https://github.com/colin-kiegel/rust-derive-builder | Solo compilazione |
| `dlmalloc` | 0.2.14 | MIT OR Apache-2.0 | https://github.com/alexcrichton/dlmalloc-rs | Tramite `ptts` |
| `dyn-stack` | 0.13.2 | MIT | https://codeberg.org/sarah-quinones/dyn-stack | Tramite `ptts` |
| `dyn-stack-macros` | 0.1.3 | MIT | https://github.com/kitegi/dynstack | Solo compilazione |
| `ebur128` | 0.1.11 | MIT | https://github.com/sdroege/ebur128 | Tramite `ptts` |
| `either` | 1.19.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/either | Tramite `ptts` |
| `enum-as-inner` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/bluejekyll/enum-as-inner | Solo compilazione |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent | Tramite `ptts` |
| `esaxx-rs` | 0.1.10 | Apache-2.0 | https://github.com/Narsil/esaxx-rs | Tramite `ptts` |
| `fancy-regex` | 0.17.0 | MIT | https://github.com/fancy-regex/fancy-regex | Tramite `ptts` |
| `fnv` | 1.0.7 | Apache-2.0 OR MIT | https://github.com/servo/rust-fnv | Tramite `ptts` |
| `foldhash` | 0.2.0 | Zlib | https://github.com/orlp/foldhash | Tramite `ptts` |
| `getrandom` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom | Tramite `ptts` |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom | Tramite `ptts` |
| `half` | 2.7.1 | MIT OR Apache-2.0 | https://github.com/VoidStarKat/half-rs | Tramite `ptts` |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown | Tramite `ptts` |
| `heck` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck | Tramite `ptts` |
| `hermit-abi` | 0.5.3 | MIT OR Apache-2.0 | https://github.com/hermit-os/hermit-rs | Tramite `ptts` |
| `ident_case` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/TedDriggs/ident_case | Tramite `ptts` |
| `itertools` | 0.14.0 | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools | Tramite `ptts` |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa | Tramite `ptts` |
| `js-sys` | 0.3.108 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys | Tramite `ptts` |
| `libc` | 0.2.192 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | Tramite `ptts` |
| `libm` | 0.2.16 | MIT | https://github.com/rust-lang/compiler-builtins | Tramite `ptts` |
| `log` | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log | Tramite `ptts` |
| `macro_rules_attribute` | 0.2.3 | Apache-2.0 OR MIT OR Zlib | https://github.com/danielhenrymantilla/macro_rules_attribute-rs | Tramite `ptts` |
| `macro_rules_attribute-proc_macro` | 0.2.3 | Apache-2.0 OR MIT OR Zlib | https://github.com/danielhenrymantilla/macro_rules_attribute-rs | Solo compilazione |
| `memchr` | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr | Tramite `ptts` |
| `memmap2` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/RazrFalcon/memmap2-rs | Tramite `ptts` |
| `minimal-lexical` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/Alexhuszagh/minimal-lexical | Tramite `ptts` |
| `monostate` | 0.1.18 | MIT OR Apache-2.0 | https://github.com/dtolnay/monostate | Tramite `ptts` |
| `monostate-impl` | 0.1.18 | MIT OR Apache-2.0 | https://github.com/dtolnay/monostate | Solo compilazione |
| `nom` | 7.1.3 | MIT | https://github.com/Geal/nom | Tramite `ptts` |
| `num-complex` | 0.4.6 | MIT OR Apache-2.0 | https://github.com/rust-num/num-complex | Tramite `ptts` |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits | Tramite `ptts` |
| `num_cpus` | 1.17.0 | MIT OR Apache-2.0 | https://github.com/seanmonstar/num_cpus | Tramite `ptts` |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell | Tramite `ptts` |
| `paste` | 1.0.15 | MIT OR Apache-2.0 | https://github.com/dtolnay/paste | Solo compilazione |
| `pastey` | 0.2.4 | MIT OR Apache-2.0 | https://github.com/as1100k/pastey | Solo compilazione |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite | Tramite `ptts` |
| `ppv-lite86` | 0.2.21 | MIT OR Apache-2.0 | https://github.com/cryptocorrosion/cryptocorrosion | Tramite `ptts` |
| `proc-macro2` | 1.0.113 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 | Tramite `ptts` |
| `ptts` | 0.10.2 | MIT OR Apache-2.0 | https://github.com/gradium-ai/xn-ptts | Dal testo al suono, con il modello |
| `pulp` | 0.22.3 | MIT | https://github.com/sarah-quinones/pulp | Tramite `ptts` |
| `pulp-wasm-simd-flag` | 0.1.1 | MIT | https://github.com/sarah-quinones/pulp | Tramite `ptts` |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote | Tramite `ptts` |
| `r-efi` | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi | Tramite `ptts` |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi | Tramite `ptts` |
| `rand` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Tramite `ptts` |
| `rand_chacha` | 0.9.0 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Tramite `ptts` |
| `rand_core` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Tramite `ptts` |
| `rand_distr` | 0.5.1 | MIT OR Apache-2.0 | https://github.com/rust-random/rand_distr | Tramite `ptts` |
| `raw-cpuid` | 11.6.0 | MIT | https://github.com/gz/rust-cpuid | Tramite `ptts` |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon | Tramite `ptts` |
| `rayon-cond` | 0.4.0 | Apache-2.0 OR MIT | https://github.com/cuviper/rayon-cond | Tramite `ptts` |
| `rayon-core` | 1.13.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon | Tramite `ptts` |
| `reborrow` | 0.5.5 | MIT | https://github.com/sarah-ek/reborrow | Tramite `ptts` |
| `regex` | 1.13.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Tramite `ptts` |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Tramite `ptts` |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Tramite `ptts` |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion | Solo compilazione |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 | https://github.com/dtolnay/ryu | Tramite `ptts` |
| `safetensors` | 0.7.0 | Apache-2.0 | https://github.com/huggingface/safetensors | Tramite `ptts` |
| `same-file` | 1.0.6 | Unlicense OR MIT | https://github.com/BurntSushi/same-file | Tramite `ptts` |
| `seq-macro` | 0.3.6 | MIT OR Apache-2.0 | https://github.com/dtolnay/seq-macro | Solo compilazione |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Tramite `ptts` |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Tramite `ptts` |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Solo compilazione |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json | Tramite `ptts` |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec | Tramite `ptts` |
| `spm_precompiled` | 0.1.4 | Apache-2.0 | https://github.com/huggingface/spm_precompiled | Tramite `ptts` |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait | Tramite `ptts` |
| `static_assertions` | 1.1.0 | MIT OR Apache-2.0 | https://github.com/nvzqz/static-assertions-rs | Tramite `ptts` |
| `strsim` | 0.11.1 | MIT | https://github.com/rapidfuzz/strsim-rs | Tramite `ptts` |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Tramite `ptts` |
| `syn` | 3.0.12 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Tramite `ptts` |
| `synstructure` | 0.14.0 | MIT | https://github.com/mystor/synstructure | Tramite `ptts` |
| `sysctl` | 0.6.0 | MIT | https://github.com/johalun/sysctl-rs | Tramite `ptts` |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Tramite `ptts` |
| `thiserror` | 2.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Tramite `ptts` |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `thiserror-impl` | 2.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `tokenizers` | 0.23.2 | Apache-2.0 | https://github.com/huggingface/tokenizers | Dal testo ai numeri che il modello riceve |
| `tokio` | 1.55.1 | MIT | https://github.com/tokio-rs/tokio | Tramite `ptts` |
| `tracing` | 0.1.45 | MIT | https://github.com/tokio-rs/tracing | Tramite `ptts` |
| `tracing-attributes` | 0.1.32 | MIT | https://github.com/tokio-rs/tracing | Solo compilazione |
| `tracing-core` | 0.1.37 | MIT | https://github.com/tokio-rs/tracing | Tramite `ptts` |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident | Tramite `ptts` |
| `unicode-normalization-alignments` | 0.1.12 | MIT OR Apache-2.0 | https://github.com/n1t0/unicode-normalization | Tramite `ptts` |
| `unicode-segmentation` | 1.14.0 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-segmentation | Tramite `ptts` |
| `unicode_categories` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/swgillespie/unicode-categories | Tramite `ptts` |
| `version_check` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/SergioBenitez/version_check | Tramite `ptts` |
| `walkdir` | 2.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/walkdir | Tramite `ptts` |
| `wasip2` | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs | Tramite `ptts` |
| `wasm-bindgen` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen | Tramite `ptts` |
| `wasm-bindgen-macro` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro | Solo compilazione |
| `wasm-bindgen-macro-support` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support | Tramite `ptts` |
| `wasm-bindgen-shared` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared | Tramite `ptts` |
| `winapi-util` | 0.1.11 | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util | Tramite `ptts` |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Tramite `ptts` |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Tramite `ptts` |
| `wit-bindgen` | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen | Tramite `ptts` |
| `xn` | 0.2.16 | MIT OR Apache-2.0 | https://github.com/LaurentMazare/xn | Calcoli del modello |
| `xn-gemm` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `xn-gemm-c32` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `xn-gemm-c64` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `xn-gemm-common` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `xn-gemm-f16` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `xn-gemm-f32` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `xn-gemm-f64` | 0.20.2 | MIT | https://github.com/gradium-ai/gemm | Tramite `ptts` |
| `yoke` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Tramite `ptts` |
| `yoke-derive` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Tramite `ptts` |
| `zerocopy-derive` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Solo compilazione |
| `zerofrom` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Tramite `ptts` |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
| `zmij` | 1.0.23 | MIT | https://github.com/dtolnay/zmij | Tramite `ptts` |
