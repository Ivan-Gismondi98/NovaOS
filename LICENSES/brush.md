# Componenti di `brush`

`terminal/nova-brush` è la shell di NOVA OS: [brush](https://github.com/reubeno/brush), compatibile con bash e scritta in Rust. `brush-core` 0.6.0 e `brush-builtins` 0.3.0 sono nel repository, con [poche modifiche](../third_party/README.md). Le altre librerie arrivano da crates.io, senza modifiche; versioni e impronte sono in `terminal/nova-brush/Cargo.lock`. Verificato il 28 dicembre 2026.

Il programma per NOVA OS contiene 116 librerie, tutte con licenze permissive e nessuna in C. Altre 39 servono solo a compilarlo; 76 riguardano altri sistemi e non si compilano. Chi distribuisce il programma deve includerne i testi. Oggi non viene distribuito.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `ahash` | 0.8.17 | MIT OR Apache-2.0 | https://github.com/tkaitchuck/ahash | Collegato |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick | Collegato |
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 | https://github.com/zakarumych/allocator-api2 | Collegato |
| `anstream` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle | Collegato |
| `anstyle` | 1.0.15 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle | Collegato |
| `anstyle-parse` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle | Collegato |
| `anstyle-query` | 1.1.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle | Collegato |
| `anstyle-wincon` | 3.0.12 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle | Altri sistemi |
| `archery` | 1.2.3 | MIT | https://github.com/orium/archery | Collegato |
| `arrayvec` | 0.7.9 | MIT OR Apache-2.0 | https://github.com/bluss/arrayvec | Collegato |
| `async-recursion` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/dcchut/async-recursion | Solo compilazione |
| `async-trait` | 0.1.95 | MIT OR Apache-2.0 | https://github.com/dtolnay/async-trait | Solo compilazione |
| `autocfg` | 1.5.2 | MIT OR Apache-2.0 | https://github.com/cuviper/autocfg | Solo compilazione |
| `bigdecimal` | 0.4.11 | MIT OR Apache-2.0 | https://github.com/akubera/bigdecimal-rs | Collegato |
| `bit-set` | 0.8.0 | MIT OR Apache-2.0 | https://github.com/contain-rs/bit-set | Collegato |
| `bit-vec` | 0.8.0 | MIT OR Apache-2.0 | https://github.com/contain-rs/bit-vec | Collegato |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Altri sistemi |
| `bon` | 3.11.0 | MIT OR Apache-2.0 | https://github.com/elastio/bon | Collegato |
| `bon-macros` | 3.11.0 | MIT OR Apache-2.0 | https://github.com/elastio/bon | Solo compilazione |
| `brush-builtins` | 0.3.0 | MIT | https://github.com/reubeno/brush | Collegato, [modificato](../third_party/README.md) |
| `brush-core` | 0.6.0 | MIT | https://github.com/reubeno/brush | Collegato, [modificato](../third_party/README.md) |
| `brush-parser` | 0.5.0 | MIT | https://github.com/reubeno/brush | Collegato |
| `brush-winnow-args-adapter` | 0.1.0 | MIT | https://github.com/reubeno/brush | Collegato |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo | Altri sistemi |
| `bytes` | 1.12.2 | MIT | https://github.com/tokio-rs/bytes | Collegato |
| `cached` | 2.0.2 | MIT | https://github.com/jaemk/cached | Collegato |
| `cached_proc_macro` | 2.0.0 | MIT | https://github.com/jaemk/cached | Solo compilazione |
| `cached_proc_macro_types` | 1.0.0 | MIT | https://github.com/jaemk/cached | Collegato |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if | Collegato |
| `cfg_aliases` | 0.2.2 | MIT | https://github.com/katharostech/cfg_aliases | Altri sistemi |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/stream-ciphers | Collegato |
| `check_elevation` | 0.3.0 | BSD-3-Clause | https://github.com/h4rldev/check_elevation | Altri sistemi |
| `clap` | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap | Collegato |
| `clap_builder` | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap | Collegato |
| `clap_lex` | 1.1.2 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap | Collegato |
| `color-print` | 0.3.7 | MIT OR Apache-2.0 | https://gitlab.com/dajoha/color-print | Collegato |
| `color-print-proc-macro` | 0.3.7 | MIT OR Apache-2.0 | https://gitlab.com/dajoha/color-print | Solo compilazione |
| `colorchoice` | 1.0.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle | Collegato |
| `command-fds` | 0.3.4 | Apache-2.0 | https://github.com/google/command-fds | Altri sistemi |
| `cpufeatures` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils | Collegato |
| `darling` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `darling` | 0.24.1 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `darling_core` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `darling_core` | 0.24.1 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `darling_macro` | 0.20.11 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `darling_macro` | 0.24.1 | MIT | https://github.com/TedDriggs/darling | Solo compilazione |
| `displaydoc` | 0.2.7 | MIT OR Apache-2.0 | https://github.com/yaahc/displaydoc | Solo compilazione |
| `dlmalloc` | 0.2.14 | MIT OR Apache-2.0 | https://github.com/alexcrichton/dlmalloc-rs | Collegato |
| `either` | 1.19.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/either | Collegato |
| `equivalent` | 1.0.3 | MIT OR Apache-2.0 | https://github.com/indexmap-rs/equivalent | Collegato |
| `errno` | 0.3.15 | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno | Altri sistemi |
| `fancy-regex` | 0.20.2 | MIT | https://github.com/fancy-regex/fancy-regex | Collegato |
| `fluent` | 0.17.0 | MIT OR Apache-2.0 | https://github.com/projectfluent/fluent-rs | Collegato |
| `fluent-bundle` | 0.16.0 | MIT OR Apache-2.0 | https://github.com/projectfluent/fluent-rs | Collegato |
| `fluent-langneg` | 0.13.1 | MIT OR Apache-2.0 | https://github.com/projectfluent/fluent-langneg-rs | Collegato |
| `fluent-syntax` | 0.12.0 | MIT OR Apache-2.0 | https://github.com/projectfluent/fluent-rs | Collegato |
| `fnv` | 1.0.7 | MIT OR Apache-2.0 | https://github.com/servo/rust-fnv | Solo compilazione |
| `foldhash` | 0.2.0 | Zlib | https://github.com/orlp/foldhash | Collegato |
| `futures` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-channel` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-core` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-executor` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-io` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-macro` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Solo compilazione |
| `futures-sink` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-task` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `futures-util` | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs | Collegato |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom | Collegato |
| `glob` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/rust-lang/glob | Altri sistemi |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown | Collegato |
| `heck` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck | Solo compilazione |
| `hex` | 0.4.3 | MIT OR Apache-2.0 | https://github.com/KokaKiwi/rust-hex | Altri sistemi |
| `hostname` | 0.4.2 | MIT | https://github.com/djc/hostname | Altri sistemi |
| `icu_collections` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `icu_locale` | 2.4.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `icu_locale_core` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `icu_locale_data` | 2.4.1 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `icu_locale_fallback` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `icu_locale_fallback_data` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `icu_provider` | 2.4.0 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `ident_case` | 1.0.1 | MIT OR Apache-2.0 | https://github.com/TedDriggs/ident_case | Solo compilazione |
| `indenter` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/yaahc/indenter | Collegato |
| `inherent` | 1.0.14 | MIT OR Apache-2.0 | https://github.com/dtolnay/inherent | Solo compilazione |
| `intl-memoizer` | 0.5.3 | MIT OR Apache-2.0 | https://github.com/projectfluent/fluent-rs | Collegato |
| `intl_pluralrules` | 7.0.2 | MIT OR Apache-2.0 | https://github.com/zbraniecki/pluralrules | Collegato |
| `is_terminal_polyfill` | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/is_terminal_polyfill | Collegato |
| `itertools` | 0.15.0 | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools | Collegato |
| `jiff` | 0.2.46 | Unlicense OR MIT | https://github.com/BurntSushi/jiff | Collegato |
| `jiff-core` | 0.1.8 | Unlicense OR MIT | https://github.com/BurntSushi/jiff | Collegato |
| `jiff-static` | 0.2.46 | Unlicense OR MIT | https://github.com/BurntSushi/jiff | Altri sistemi |
| `jiff-tzdb` | 0.1.10 | Unlicense OR MIT | https://github.com/BurntSushi/jiff | Altri sistemi |
| `jiff-tzdb-platform` | 0.1.3 | Unlicense OR MIT | https://github.com/BurntSushi/jiff | Altri sistemi |
| `js-sys` | 0.3.108 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys | Altri sistemi |
| `libc` | 0.2.192 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | Altri sistemi |
| `libm` | 0.2.16 | MIT | https://github.com/rust-lang/compiler-builtins | Collegato |
| `libredox` | 0.1.25 | MIT | https://gitlab.redox-os.org/redox-os/libredox | Altri sistemi |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys | Altri sistemi |
| `litemap` | 0.8.3 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Collegato |
| `log` | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log | Altri sistemi |
| `memchr` | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr | Collegato |
| `minimal-lexical` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/Alexhuszagh/minimal-lexical | Solo compilazione |
| `mio` | 1.2.6 | MIT | https://github.com/tokio-rs/mio | Altri sistemi |
| `nix` | 0.31.4 | MIT | https://github.com/nix-rust/nix | Altri sistemi |
| `nix` | 0.32.0 | MIT | https://github.com/nix-rust/nix | Altri sistemi |
| `nom` | 7.1.3 | MIT | https://github.com/Geal/nom | Solo compilazione |
| `normalize-path` | 0.2.3 | MIT OR Apache-2.0 | https://github.com/cargo-bins/cargo-binstall | Collegato |
| `num-bigint` | 0.4.8 | MIT OR Apache-2.0 | https://github.com/rust-num/num-bigint | Collegato |
| `num-integer` | 0.1.47 | MIT OR Apache-2.0 | https://github.com/rust-num/num-integer | Collegato |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits | Collegato |
| `objc2-core-foundation` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | Altri sistemi |
| `objc2-system-configuration` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | Altri sistemi |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell | Collegato |
| `once_cell_polyfill` | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/once_cell_polyfill | Altri sistemi |
| `os_display` | 0.1.4 | MIT | https://github.com/blyxxyz/os_display | Collegato |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Collegato |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Collegato |
| `peg` | 0.8.6 | MIT | https://github.com/kevinmehall/rust-peg | Collegato |
| `peg-macros` | 0.8.6 | MIT | https://github.com/kevinmehall/rust-peg | Solo compilazione |
| `peg-runtime` | 0.8.6 | MIT | https://github.com/kevinmehall/rust-peg | Collegato |
| `phf` | 0.11.3 | MIT | https://github.com/rust-phf/rust-phf | Altri sistemi |
| `phf_codegen` | 0.11.3 | MIT | https://github.com/rust-phf/rust-phf | Altri sistemi |
| `phf_generator` | 0.11.3 | MIT | https://github.com/rust-phf/rust-phf | Altri sistemi |
| `phf_shared` | 0.11.3 | MIT | https://github.com/rust-phf/rust-phf | Altri sistemi |
| `pin-project-lite` | 0.2.19 | MIT OR Apache-2.0 | https://github.com/taiki-e/pin-project-lite | Collegato |
| `portable-atomic` | 1.15.0 | MIT OR Apache-2.0 | https://github.com/taiki-e/portable-atomic | Altri sistemi |
| `portable-atomic-util` | 0.2.8 | MIT OR Apache-2.0 | https://github.com/taiki-e/portable-atomic-util | Altri sistemi |
| `potential_utf` | 0.1.6 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `prettyplease` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/dtolnay/prettyplease | Solo compilazione |
| `proc-macro2` | 1.0.113 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 | Solo compilazione |
| `procfs` | 0.18.0 | MIT OR Apache-2.0 | https://github.com/eminence/procfs | Altri sistemi |
| `procfs-core` | 0.18.0 | MIT OR Apache-2.0 | https://github.com/eminence/procfs | Altri sistemi |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote | Solo compilazione |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi | Altri sistemi |
| `rand` | 0.10.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Collegato |
| `rand` | 0.8.8 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Altri sistemi |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 | https://github.com/rust-random/rand_core | Collegato |
| `rand_core` | 0.6.4 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Altri sistemi |
| `redox_syscall` | 0.5.18 | MIT | https://gitlab.redox-os.org/redox-os/syscall | Altri sistemi |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Collegato |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex | Collegato |
| `rlimit` | 0.11.0 | MIT | https://github.com/Nugine/rlimit | Altri sistemi |
| `rpds` | 1.2.1 | MIT | https://github.com/orium/rpds | Collegato |
| `rustc-hash` | 2.1.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/rustc-hash | Collegato |
| `rustix` | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix | Altri sistemi |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion | Altri sistemi |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard | Collegato |
| `self_cell` | 1.3.0 | Apache-2.0 OR GPL-2.0-only | https://github.com/Voultapher/self_cell | Collegato |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Altri sistemi |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Altri sistemi |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde | Altri sistemi |
| `signal-hook-registry` | 1.4.9 | MIT OR Apache-2.0 | https://github.com/vorner/signal-hook | Altri sistemi |
| `siphasher` | 1.0.6 | MIT OR Apache-2.0 | https://github.com/jedisct1/rust-siphash | Altri sistemi |
| `slab` | 0.4.12 | MIT | https://github.com/tokio-rs/slab | Collegato |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec | Collegato |
| `socket2` | 0.6.7 | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 | Altri sistemi |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait | Collegato |
| `strsim` | 0.11.1 | MIT | https://github.com/rapidfuzz/strsim-rs | Collegato |
| `strum` | 0.28.0 | MIT | https://github.com/Peternator7/strum | Collegato |
| `strum_macros` | 0.28.0 | MIT | https://github.com/Peternator7/strum | Solo compilazione |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Solo compilazione |
| `syn` | 3.0.12 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Solo compilazione |
| `synstructure` | 0.14.0 | MIT | https://github.com/mystor/synstructure | Solo compilazione |
| `terminal_size` | 0.4.4 | MIT OR Apache-2.0 | https://github.com/eminence/terminal-size | Collegato |
| `terminfo` | 0.9.0 | WTFPL | https://github.com/meh/rust-terminfo | Altri sistemi |
| `thiserror` | 2.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Collegato |
| `thiserror-impl` | 2.0.27 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `tinystr` | 0.8.5 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `tokio` | 1.55.1 | MIT | https://github.com/tokio-rs/tokio | Collegato |
| `tokio-macros` | 2.7.2 | MIT | https://github.com/tokio-rs/tokio | Solo compilazione |
| `tracing` | 0.1.45 | MIT | https://github.com/tokio-rs/tracing | Collegato |
| `tracing-attributes` | 0.1.32 | MIT | https://github.com/tokio-rs/tracing | Solo compilazione |
| `tracing-core` | 0.1.37 | MIT | https://github.com/tokio-rs/tracing | Collegato |
| `triomphe` | 0.1.17 | MIT OR Apache-2.0 | https://github.com/Manishearth/triomphe | Collegato |
| `type-map` | 0.5.1 | MIT OR Apache-2.0 | https://github.com/kardeiz/type-map | Collegato |
| `unic-langid` | 0.9.6 | MIT OR Apache-2.0 | https://github.com/zbraniecki/unic-locale | Collegato |
| `unic-langid-impl` | 0.9.6 | MIT OR Apache-2.0 | https://github.com/zbraniecki/unic-locale | Collegato |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident | Solo compilazione |
| `unicode-width` | 0.2.3 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width | Collegato |
| `unit-prefix` | 0.5.2 | MIT | https://codeberg.org/commons-rs/unit-prefix | Collegato |
| `utf8-chars` | 3.0.7 | MIT OR Apache-2.0 | https://github.com/A1-Triard/utf8-chars | Collegato |
| `utf8_iter` | 1.1.0 | MIT OR Apache-2.0 | https://github.com/hsivonen/utf8_iter | Collegato |
| `utf8parse` | 0.2.2 | MIT OR Apache-2.0 | https://github.com/alacritty/vte | Collegato |
| `utf_types` | 1.0.0 | MIT OR Apache-2.0 | https://github.com/hsivonen/utf_types | Collegato |
| `uucore` | 0.12.0 | MIT | https://github.com/uutils/coreutils/tree/main/src/uucore | Collegato |
| `uucore_procs` | 0.12.0 | MIT | https://github.com/uutils/coreutils/tree/main/src/uucore_procs | Solo compilazione |
| `uuid` | 1.30.0 | MIT OR Apache-2.0 | https://github.com/uuid-rs/uuid | Altri sistemi |
| `uuid-rng-internal` | 1.30.0 | MIT OR Apache-2.0 | https://github.com/uuid-rs/uuid | Altri sistemi |
| `uzers` | 0.12.2 | MIT | https://github.com/rustadopt/uzers-rs | Altri sistemi |
| `version_check` | 0.9.5 | MIT OR Apache-2.0 | https://github.com/SergioBenitez/version_check | Solo compilazione |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi | Altri sistemi |
| `wasi` | 0.14.7+wasi-0.2.4 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs | Altri sistemi |
| `wasip2` | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs | Altri sistemi |
| `wasite` | 1.0.2 | Apache-2.0 OR BSL-1.0 OR MIT | https://github.com/ardaku/wasite | Altri sistemi |
| `wasm-bindgen` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen | Altri sistemi |
| `wasm-bindgen-macro` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro | Altri sistemi |
| `wasm-bindgen-macro-support` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support | Altri sistemi |
| `wasm-bindgen-shared` | 0.2.131 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared | Altri sistemi |
| `web-sys` | 0.3.108 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys | Altri sistemi |
| `web-time` | 1.1.0 | MIT OR Apache-2.0 | https://github.com/daxpedda/web-time | Collegato |
| `whoami` | 2.1.3 | Apache-2.0 OR BSL-1.0 OR MIT | https://github.com/ardaku/whoami | Altri sistemi |
| `wild` | 2.2.1 | MIT OR Apache-2.0 | https://gitlab.com/kornelski/wild | Altri sistemi |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_aarch64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_aarch64_msvc` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_i686_gnu` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_i686_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_i686_msvc` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_x86_64_gnu` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_x86_64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Altri sistemi |
| `winnow` | 1.0.5 | MIT | https://github.com/winnow-rs/winnow | Collegato |
| `winnow-args` | 0.6.10 | MIT OR Apache-2.0 | https://github.com/lu-zero/winnow-args | Collegato |
| `winnow-args-derive` | 0.6.10 | MIT OR Apache-2.0 | https://github.com/lu-zero/winnow-args | Solo compilazione |
| `winnow-syn` | 0.3.1 | MIT OR Apache-2.0 | https://github.com/lu-zero/winnow-syn | Solo compilazione |
| `wit-bindgen` | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen | Altri sistemi |
| `writeable` | 0.6.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `yoke` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `yoke-derive` | 0.8.4 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Collegato |
| `zerocopy-derive` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Altri sistemi |
| `zerofrom` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
| `zerotrie` | 0.2.5 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `zerovec` | 0.11.9 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Collegato |
| `zerovec-derive` | 0.11.7 | Unicode-3.0 | https://github.com/unicode-org/icu4x | Solo compilazione |
