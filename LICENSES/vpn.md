# Componenti della VPN

Librerie usate da `network/nova-wireguard`, oltre a quelle già elencate nell'[inventario](README.md) e per le [connessioni cifrate](tls.md). Verificato il 27 dicembre 2026.

**MPL-2.0 (`gotatun-crypto`, `gotatun-noise`, `gotatun-packet`):** chi distribuisce un programma che le usa deve rendere disponibile il loro sorgente, comprese le modifiche. La licenza vale per i loro file, non per il codice NOVA. Le prime due sono copie modificate in [third_party](../third_party/README.md), con il testo della licenza.

Le altre licenze sono permissive: chi distribuisce il programma ne include i testi.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `bitfield-struct` | 0.12.1 | MIT | https://github.com/wrenger/bitfield-struct-rs | Solo compilazione |
| `bytes` | 1.12.2 | MIT | https://github.com/tokio-rs/bytes | Collegato |
| `cfg_aliases` | 0.2.2 | MIT | https://github.com/katharostech/cfg_aliases | Solo compilazione |
| `constant_time_eq` | 0.4.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://github.com/cesarb/constant_time_eq | Collegato |
| `duplicate` | 2.0.1 | MIT OR Apache-2.0 | https://github.com/Emoun/duplicate | Solo compilazione |
| `either` | 1.19.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/either | Collegato |
| `eyre` | 0.6.14 | MIT OR Apache-2.0 | https://github.com/eyre-rs/eyre | Collegato |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom | Collegato |
| `gotatun-crypto` | 0.1.0 | **MPL-2.0** | https://github.com/mullvad/gotatun | Collegato, modificato |
| `gotatun-noise` | 0.1.0 | **MPL-2.0** | https://github.com/mullvad/gotatun | Collegato, modificato |
| `gotatun-packet` | 0.1.0 | **MPL-2.0** | https://github.com/mullvad/gotatun | Collegato |
| `indenter` | 0.3.4 | MIT OR Apache-2.0 | https://github.com/yaahc/indenter | Collegato |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Collegato |
| `memoffset` | 0.9.1 | MIT | https://github.com/Gilnaa/memoffset | Altri sistemi, non collegato a NOVA OS |
| `mock_instant` | 0.6.1 | 0BSD | https://github.com/museun/mock_instant | Solo prove |
| `nix` | 0.31.4 | MIT | https://github.com/nix-rust/nix | Altri sistemi, non collegato a NOVA OS |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Collegato |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot | Collegato |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite | Collegato |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi | Altri sistemi, non collegato a NOVA OS |
| `rand` | 0.10.5 | MIT OR Apache-2.0 | https://github.com/rust-random/rand | Collegato |
| `redox_syscall` | 0.5.18 | MIT | https://gitlab.redox-os.org/redox-os/syscall | Altri sistemi, non collegato a NOVA OS |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard | Collegato |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec | Collegato |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Collegato |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `tracing` | 0.1.45 | MIT | https://github.com/tokio-rs/tracing | Collegato |
| `tracing-attributes` | 0.1.32 | MIT | https://github.com/tokio-rs/tracing | Solo compilazione |
| `tracing-core` | 0.1.37 | MIT | https://github.com/tokio-rs/tracing | Collegato |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Collegato |
| `zerocopy-derive` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy | Solo compilazione |
