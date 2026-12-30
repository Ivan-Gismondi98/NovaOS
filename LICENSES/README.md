# Inventario delle licenze

Ultimo aggiornamento: 26 dicembre 2026.

## Licenza di NOVA OS

Non ancora scelta: vedere A-01 nel [registro delle decisioni](../docs/decisions/README.md). I testi delle licenze saranno aggiunti in questa cartella dopo la scelta.

## Componenti di terze parti inclusi o collegati

`nova-dev`, `nova-encrypted-names`, `nova-app-manifest`, `nova-package`, `nova-packages`, `nova-package-protocol`, `nova-package-client`, `nova-package-service`, `nova-packages-test`, `nova-app-protocol`, `nova-app-client`, `nova-app-manager`, `nova-repository`, `nova-repository-client`, `nova-sound-manager`, `nova-system-sounds`, `nova-system-sounds-client`, `nova-hal`, `nova-abi`, `nova-acpi`, `nova-boot-screen`, `nova-boot-slots`, `nova-install-plan`, `nova-installer`, `nova-recovery`, `nova-boot-selector`, `nova-boot-loader`, `nova-loader`, `nova-system-image`, `nova-linux-abi`, `nova-linux-runtime`, `nova-linux-test`, `nova-update-client`, `nova-update-protocol`, `nova-update-service`, `nova-capability`, `nova-elf`, `nova-block`, `nova-block-client`, `nova-device-manager`, `nova-disk-driver`, `nova-disk-server`, `nova-driver`, `nova-driver-manifest`, `nova-ethernet`, `nova-ethernet-driver`, `nova-ethernet-port`, `nova-intel-ethernet`, `nova-net-client`, `nova-net-protocol`, `nova-net-simulator`, `nova-net-stack`, `nova-network-service`, `nova-random-driver`, `nova-audit`, `nova-audit-log`, `nova-identity`, `nova-identity-client`, `nova-identity-protocol`, `nova-identity-test`, `nova-launcher`, `nova-permission-engine`, `nova-permissions`, `nova-permissions-client`, `nova-permissions-test`, `nova-secrets-client`, `nova-secrets-protocol`, `nova-secrets-service`, `nova-service`, `nova-service-declaration`, `nova-service-manager`, `nova-service-registry`, `nova-supervision`, `nova-system`, `nova-session`, `nova-program`, `nova-std-test`, `nova-test-program`, `nova-memory`, `nova-pci`, `nova-scheduler`, `nova-time`, `nova-nvme`, `nova-hda`, `nova-hid`, `nova-input-server`, `nova-usb`, `nova-usb-driver`, `nova-radio`, `nova-simulated-radio`, `nova-realtek-wifi`, `nova-wireless-driver`, `nova-usb-storage`, `nova-usb-audio`, `nova-sound-server`, `nova-xhci`, `nova-registers`, `nova-virtio`, `nova-vfs`, `nova-backup`, `nova-backup-test`, `nova-disk-repair`, `nova-disk-repair-test`, `nova-file-protocol`, `nova-file-server`, `nova-partition`, `nova-storage`, `nova-volumes`, `nova-volume-manager`, `nova-iommu` e `nova-boot-protocol` non usano direttamente librerie esterne oltre a quelle standard di Rust e, per azzerare i segreti, `zeroize`. `linked_list_allocator` serve a `nova-kernel`, `rsext4` e `thiserror` a `nova-filesystem`, `argon2` a `nova-accounts`, `chacha20poly1305` a `nova-secrets`, `dlmalloc` a `nova-rt`, le altre dipendenze a `boot/nova-uefi-app`. Le versioni esatte e le impronte sono in `Cargo.lock`. La fonte è crates.io. I componenti modificati sono `argon2`, `rsext4`, `smoltcp`, `hexyl`, `servo-net`, `servo-layout` e `servo-script` (solo nel motore di NOVA Browser) e la libreria standard di Rust: le modifiche sono in [`third_party`](../third_party/README.md). `rustc-std-workspace-core` compare in `Cargo.lock` ma non viene usato: nella compilazione della libreria standard lo sostituisce il codice di Rust.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|
| `linked_list_allocator` | 0.10.6 | Apache-2.0 OR MIT | https://github.com/phil-opp/linked-list-allocator | Heap del kernel, senza funzioni facoltative | Nessuna | 26 dicembre 2026 |
| `uefi` | 0.42.0 | MIT OR Apache-2.0 | https://github.com/rust-osdev/uefi-rs | Accesso ai servizi UEFI | Nessuna | 26 dicembre 2026 |
| `uefi-raw` | 0.18.0 | MIT OR Apache-2.0 | https://github.com/rust-osdev/uefi-rs | Collegato tramite `uefi` | Nessuna | 26 dicembre 2026 |
| `ucs2` | 0.3.3 | **MPL-2.0** | https://github.com/rust-osdev/ucs2-rs | Collegato tramite `uefi` | Nessuna | 26 dicembre 2026 |
| `bit_field` | 0.10.4 | MIT OR Apache-2.0 | https://github.com/phil-opp/rust-bit-field | Collegato tramite `ucs2` | Nessuna | 26 dicembre 2026 |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Collegato tramite `uefi` e `rsext4` | Nessuna | 26 dicembre 2026 |
| `log` | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log | Collegato tramite `uefi` | Nessuna | 26 dicembre 2026 |
| `rsext4` | 0.9.2 | Apache-2.0 | https://github.com/Starry-OS/rsext4 | Filesystem ext4 | [Quattro correzioni](../third_party/README.md) | 26 dicembre 2026 |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Collegato tramite `rsext4` | Nessuna | 26 dicembre 2026 |
| `dlmalloc` | 0.2.14 | MIT OR Apache-2.0 | https://github.com/alexcrichton/dlmalloc-rs | Memoria dinamica dei programmi | Nessuna | 26 dicembre 2026 |
| `argon2` | 0.6.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/password-hashes | Password degli utenti | [Una modifica](../third_party/README.md) | 26 dicembre 2026 |
| `blake2` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes | Nomi e chiavi delle copie di sicurezza; collegato anche tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `digest` | 0.11.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `block-buffer` | 0.12.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `crypto-common` | 0.2.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `hybrid-array` | 0.4.16 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hybrid-array | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `typenum` | 1.20.1 | MIT OR Apache-2.0 | https://github.com/paholg/typenum | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `ctutils` | 0.4.9 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `cmov` | 0.5.4 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `base64ct` | 1.8.3 | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils | Chiavi e segreti azzerati dopo l'uso | Nessuna | 26 dicembre 2026 |
| `cpufeatures` | 0.3.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils | Collegato tramite `argon2` | Nessuna | 26 dicembre 2026 |
| `chacha20poly1305` | 0.11.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs | Cifratura dei segreti e delle copie di sicurezza | Nessuna | 26 dicembre 2026 |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/stream-ciphers | Collegato tramite `chacha20poly1305` e `smoltcp` | Nessuna | 26 dicembre 2026 |
| `poly1305` | 0.9.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes | Collegato tramite `chacha20poly1305` | Nessuna | 26 dicembre 2026 |
| `aead` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits | Collegato tramite `chacha20poly1305` | Nessuna | 26 dicembre 2026 |
| `cipher` | 0.5.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits | Collegato tramite `chacha20poly1305` | Nessuna | 26 dicembre 2026 |
| `universal-hash` | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits | Collegato tramite `chacha20poly1305` | Nessuna | 26 dicembre 2026 |
| `inout` | 0.2.6 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils | Collegato tramite `chacha20poly1305` | Nessuna | 26 dicembre 2026 |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if | Collegato tramite `dlmalloc` e `smoltcp` | Nessuna | 26 dicembre 2026 |
| `smoltcp` | 0.14.0 | 0BSD | https://github.com/smoltcp-rs/smoltcp | Protocolli TCP/IP | [Numeri casuali](../third_party/README.md) | 26 dicembre 2026 |
| `managed` | 0.8.0 | 0BSD | https://github.com/m-labs/rust-managed | Collegato tramite `smoltcp` | Nessuna | 26 dicembre 2026 |
| `heapless` | 0.9.4 | MIT OR Apache-2.0 | https://github.com/rust-embedded/heapless | Collegato tramite `smoltcp` | Nessuna | 26 dicembre 2026 |
| `hash32` | 0.3.1 | MIT OR Apache-2.0 | https://github.com/japaric/hash32 | Collegato tramite `heapless` | Nessuna | 26 dicembre 2026 |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait | Collegato tramite `heapless` | Nessuna | 26 dicembre 2026 |
| `byteorder` | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder | Collegato tramite `smoltcp` e `hash32` | Nessuna | 26 dicembre 2026 |
| `bitflags` | 1.3.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Collegato tramite `smoltcp` | Nessuna | 26 dicembre 2026 |
| `ptr_meta` | 0.3.2 | MIT | https://github.com/rkyv/ptr_meta | Collegato tramite `uefi` | Nessuna | 26 dicembre 2026 |
| `uguid` | 2.2.1 | MIT OR Apache-2.0 | https://github.com/google/gpt-disk-rs | Collegato tramite `uefi` | Nessuna | 26 dicembre 2026 |
| `uefi-macros` | 0.20.0 | MIT OR Apache-2.0 | https://github.com/rust-osdev/uefi-rs | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `ptr_meta_derive` | 0.3.2 | MIT | https://github.com/rkyv/ptr_meta | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `proc-macro2` | 1.0.108 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `thiserror-impl` | 2.0.24 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `syn` | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `unicode-width` | 0.2.3 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width | Larghezza dei caratteri nel terminale | Nessuna | 27 dicembre 2026 |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `ed25519-dalek` | 3.0.0 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek | Firma dei pacchetti | Nessuna | 26 dicembre 2026 |
| `curve25519-dalek` | 5.1.0 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek | Collegato tramite `ed25519-dalek` | Nessuna | 26 dicembre 2026 |
| `subtle` | 2.6.1 | BSD-3-Clause | https://github.com/dalek-cryptography/subtle | Collegato tramite `ed25519-dalek` | Nessuna | 26 dicembre 2026 |
| `ed25519` | 3.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/signatures | Collegato tramite `ed25519-dalek` | Nessuna | 26 dicembre 2026 |
| `signature` | 3.0.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/traits | Collegato tramite `ed25519-dalek` | Nessuna | 26 dicembre 2026 |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes | Impronte dei file nei pacchetti | Nessuna | 26 dicembre 2026 |
| `curve25519-dalek-derive` | 0.1.1 | MIT OR Apache-2.0 | https://github.com/dalek-cryptography/curve25519-dalek | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `rustc_version` | 0.4.1 | MIT OR Apache-2.0 | https://github.com/djc/rustc-version-rs | Solo compilazione | Nessuna | 26 dicembre 2026 |
| `semver` | 1.0.28 | MIT OR Apache-2.0 | https://github.com/dtolnay/semver | Solo compilazione | Nessuna | 26 dicembre 2026 |

**BSD-3-Clause (`ed25519-dalek`, `curve25519-dalek`, `subtle`):** chi distribuisce il programma deve riportare il testo della licenza e gli autori.

**MPL-2.0 (`ucs2`):** chi distribuisce il programma deve rendere disponibile il sorgente di `ucs2` e delle sue eventuali modifiche. La licenza vale per i file di `ucs2`, non per il codice NOVA. Oggi il programma non viene distribuito.

### Libreria standard di Rust

Sorgenti del componente `rust-src` della toolchain, compilati per i programmi di NOVA OS. Finiscono solo nei programmi che usano `std`. I testi delle licenze sono nella toolchain, in `share/doc/rust`.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|
| `std`, `core`, `alloc` e crate interni | 1.100.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/rust | Libreria standard dei programmi | [Supporto di NOVA OS](../third_party/rust-std/README.md) | 26 dicembre 2026 |
| `compiler_builtins` | quella di Rust 1.100.1 | MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0) | https://github.com/rust-lang/compiler-builtins | Calcoli in virgola mobile e copie di memoria | Nessuna | 26 dicembre 2026 |
| `hashbrown` | 0.17.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown | Tabelle hash | Nessuna | 26 dicembre 2026 |
| `rustc-demangle` | 0.1.28 | MIT OR Apache-2.0 | https://github.com/rust-lang/rustc-demangle | Nomi delle funzioni negli errori | Nessuna | 26 dicembre 2026 |
| `cfg-if` | 1.0.4 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if | Collegato tramite `std` | Nessuna | 26 dicembre 2026 |
| `libc` | 0.2.189 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | Richiesto da `std`; per NOVA OS non contiene funzioni | Nessuna | 26 dicembre 2026 |

`dlmalloc` è la stessa versione usata da `nova-rt`.

### Connessioni cifrate

`nova-tls` usa `rustls`, `rustls-webpki`, `webpki-roots` e le librerie di RustCrypto e dalek: l'elenco completo è in [tls.md](tls.md). Lo usano anche `nova-net-simulator` e `nova-fuzz`, solo su Linux.

### Ora dalla rete

`nova-nts` usa `nova-tls` e, per firmare e verificare i messaggi, le tre librerie qui sotto. Verificato il 29 dicembre 2026: nessun avviso di sicurezza noto nell'elenco di RustSec.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `aes-siv` | 0.8.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs | Collegato |
| `cmac` | 0.8.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/MACs | Collegato |
| `dbl` | 0.5.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils | Collegato |

### Wi-Fi

`nova-wifi` usa le librerie di RustCrypto. Per WPA3 usa anche `p256`, già nell'[elenco delle connessioni cifrate](tls.md) con ciò che richiede. In più servono le cinque qui sotto. Verificato il 29 dicembre 2026.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `aes-kw` | 0.3.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/key-wraps | Collegato |
| `ccm` | 0.6.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs | Collegato |
| `hash2curve` | 0.14.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/elliptic-curves | Collegato |
| `pbkdf2` | 0.13.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/password-hashes | Collegato |
| `sha1` | 0.11.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes | Collegato |

### Volumi cifrati

`nova-encrypted-volume` usa le librerie di RustCrypto già elencate, più quelle qui sotto. Verificato il 30 dicembre 2026.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa | Collegato |
| `memchr` | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr | Collegato |
| `serde_json` | 1.0.158 | MIT OR Apache-2.0 | https://github.com/serde-rs/json | Collegato |
| `zmij` | 1.0.23 | MIT | https://github.com/dtolnay/zmij | Collegato |

### Scheda Wi-Fi Realtek

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|
| `rtw88` | Linux 6.8 | GPL-2.0 OR **BSD-3-Clause**, si usa la seconda; [testo](rtw88.txt) | https://kernel.org | Registri, tabelle e ordine delle operazioni di `drivers/nova-realtek-wifi` | Riscritto in Rust, solo per la RTL8821CE | 29 dicembre 2026 |
| `rtw8821c_fw.bin` | 24.11.0, da `linux-firmware` 20251125 | `LicenseRef-rtlwifi-firmware`, **non libera**; [testo](realtek-firmware.txt) | https://gitlab.com/kernel-firmware/linux-firmware | Gira dentro la scheda, senza sorgente | Nessuna: la licenza le vieta | 29 dicembre 2026 |

Il secondo non è nel repository: `cargo nova` lo scarica e lo mette solo nelle immagini per i computer veri, insieme alla licenza. La licenza vieta di decompilarlo e concede i brevetti solo per l'uso con sistemi dalla licenza approvata dalla Open Source Initiative: **da chiarire prima di distribuire NOVA OS**. Vedere la [decisione 0316](../docs/decisions/0316-driver-realtek-rtl8821ce.md).

### VPN

`nova-wireguard` usa `gotatun-noise`, con licenza MPL-2.0, e le librerie di RustCrypto e dalek: l'elenco completo è in [vpn.md](vpn.md).

### Applicazioni di ArtCraft

`cargo nova craft` prepara pacchetti separati da NOVA OS, con il programma ufficiale, Mesa e LLVM: l'elenco e ciò che comporta sono in [artcraft.md](artcraft.md).

### Voce del lettore dello schermo

`browser/nova-engine` usa Servo, con licenza MPL-2.0, e oltre 500 librerie, alcune in C e C++, anche con licenza LGPL. Restano in un programma e in un pacchetto separati da NOVA OS: l'elenco completo e ciò che comporta sono in [motore-browser.md](motore-browser.md).

`voice/nova-voice` usa eSpeak NG, con licenza **GPL-3.0-or-later**, in un programma separato: l'elenco completo e ciò che comporta sono in [voce.md](voce.md).

`voice/nova-natural-voice` usa Pocket TTS: librerie con licenze permissive e un modello di Kyutai con licenza **CC BY 4.0**, che chiede di citare l'autore. L'elenco completo è in [voce-naturale.md](voce-naturale.md).

### Modelli linguistici

`intelligence/nova-model-runner` usa Candle e tokenizers, con licenze permissive. NOVA OS non contiene modelli: quello di sviluppo, Apache-2.0, si scarica a parte. L'elenco completo è in [modelli-linguistici.md](modelli-linguistici.md).

### Programmi di terze parti

[hexyl](hexyl.md) 0.17.0, MIT OR Apache-2.0, sul disco di prova dello scenario `std`.

[brush](brush.md) 0.6.0, MIT, nella shell `terminal/nova-brush`, sul disco di prova dello scenario `shell`.

### Loader nelle immagini di prova

Non è nel repository: `cargo nova` lo scarica e lo copia nelle immagini. Vedere la [decisione 0003](../docs/decisions/0003-limine.md).

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|
| Limine, `BOOTX64.EFI`, `limine-bios.sys` e `limine-bios-hdd.h` | 12.11.3 | BSD-2-Clause; include parti 0BSD, BSD-2-Clause, MIT, Apache-2.0, CC0-1.0 e, solo per BIOS, CC-BY-3.0 | https://github.com/Limine-Bootloader/Limine | Carica il kernel | Nessuna | 26 dicembre 2026 |

Il file `3RDPARTY.md` del rilascio elenca i componenti di Limine e i loro avvisi. Vi compare anche un decodificatore derivato da codice CC-BY-3.0, che riguarda solo la versione per BIOS, usata dalla [chiavetta](../docs/decisions/0291-chiavetta-per-computer-senza-uefi.md): chiede di citare l'autore. Chi distribuisce un'immagine deve includere i file `LICENSE` e `3RDPARTY.md`. Oggi le immagini non vengono distribuite.

Le strutture in `kernel/nova-kernel/src/limine.rs` seguono la specifica del protocollo Limine, pubblicata con licenza 0BSD.

### Router per la prova del Wi-Fi

Non è nel repository né in NOVA OS: per gli scenari `wifi` e `impostazioni-wifi` `cargo nova` scarica i pacchetti di Ubuntu 24.04 da `archive.ubuntu.com`, ne controlla l'impronta e li avvia in un'altra macchina virtuale. Vedere la [decisione 0294](../docs/decisions/0294-servizio-wifi.md).

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Verificato il |
|---|---|---|---|---|---|
| Linux, con i moduli per il Wi-Fi | 6.8.0-31.31 | GPL-2.0-only | https://kernel.org | Sistema del router | 29 dicembre 2026 |
| `hostapd` | 2.10-21build4 | BSD-3-Clause | https://w1.fi/hostapd/ | Reti Wi-Fi | 29 dicembre 2026 |
| BusyBox | 1.36.1-6ubuntu3 | GPL-2.0-only | https://busybox.net | Indirizzi | 29 dicembre 2026 |
| `libnl` | 3.7.0-0.3build1 | LGPL-2.1-only | https://github.com/thom311/libnl | Richiesta da `hostapd` | 29 dicembre 2026 |

La macchina usa anche OpenSSL (Apache-2.0) e glibc (LGPL-2.1-or-later) del sistema su cui gira la prova. Il suo programma iniziale, `network/nova-wifi-router`, è del progetto. Nessuna immagine del router viene distribuita.

### Grafica

`nova-theme`, `nova-ui-core`, `nova-window-manager` e `nova-wallpaper` non usano librerie esterne. Il servizio grafico usa `vello_cpu`, `parley`, `zune-jpeg` e, per il [fuso orario](../docs/decisions/0158-fuso-orario.md), `jiff` con il database IANA, che è di pubblico dominio; RustyFiles usa `png` e `zune-jpeg`; il prototipo ne usa anche altre. L'elenco completo, con le dipendenze transitive, è in [prototipo-grafico.md](prototipo-grafico.md) e indica quali fanno parte del servizio. Chi distribuisce NOVA OS deve includere i loro avvisi di licenza. Tutte ammettono una licenza permissiva; dove è offerta anche la GPL si sceglie Apache-2.0.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|
| Noto Sans, sottoinsiemi latino, latino esteso, greco e cirillico | pacchetto 6.0.0 | OFL-1.1 | https://github.com/notofonts | Testo dell'interfaccia, anche nel servizio grafico; [testo della licenza](../graphics/nova-renderer/assets/OFL.txt) | [Conversione in TTF, meno caratteri e larghezza fissata](../graphics/nova-renderer/assets/README.md) | 26 dicembre 2026 |
| Noto Sans Hebrew, sottoinsieme | 3.001 | OFL-1.1 | https://github.com/notofonts/hebrew | Testo ebraico in ogni programma; [testo della licenza](../graphics/nova-renderer/assets/OFL-hebrew.txt) | [Meno caratteri e larghezza fissata](../graphics/nova-renderer/assets/README.md) | 28 dicembre 2026 |
| Noto Sans Arabic, sottoinsieme | 2.012 | OFL-1.1 | https://github.com/notofonts/arabic | Testo arabo in ogni programma; [testo della licenza](../graphics/nova-renderer/assets/OFL-arabic.txt) | [Meno caratteri e larghezza fissata](../graphics/nova-renderer/assets/README.md) | 28 dicembre 2026 |
| Noto Sans Mono, sottoinsieme | 2.015 | OFL-1.1 | https://github.com/notofonts/notofonts.github.io | Testo di RustyTerminal e, convertito in punti, messaggi del kernel sullo schermo; [testo della licenza](../graphics/rusty-terminal/assets/OFL.txt) | [Meno caratteri](../graphics/rusty-terminal/assets/README.md); per il kernel, [immagini di 191 caratteri](../docs/design/prototipo/README.md#avvio) | 27 dicembre 2026 |
| Noto Sans Symbols e Symbols 2, circa 1200 simboli | 2.003 e 2.008 | OFL-1.1 | https://github.com/notofonts/symbols | Simboli aggiunti al carattere di RustyTerminal; [testo della licenza](../graphics/rusty-terminal/assets/OFL.txt) | [Ridotti a una casella](../graphics/rusty-terminal/assets/README.md#simboli-aggiunti) | 29 dicembre 2026 |

### Nomi dei siti

La finestra di NOVA Browser riconosce quali server appartengono allo stesso sito con l'elenco pubblico dei suffissi.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|
| `psl` | 2.1.284 | MIT OR Apache-2.0 | https://github.com/addr-rs/psl | Regole dei suffissi, già compilate | Nessuna | 30 dicembre 2026 |
| `psl-types` | 2.0.11 | MIT OR Apache-2.0 | https://github.com/addr-rs/psl-types | Collegato tramite `psl` | Nessuna | 30 dicembre 2026 |
| Public Suffix List | quella contenuta in `psl` 2.1.284 | **MPL-2.0** | https://publicsuffix.org | Dati di `psl` | Nessuna | 30 dicembre 2026 |

### Suoni di sistema

I 40 file in `assets/audio/` non sono di terze parti: sono stati creati per NOVA OS, come dichiarato dal responsabile del progetto il 26 dicembre 2026. Il pacchetto ricevuto non indica autore, strumento o licenza. Seguono la licenza del progetto, ancora da scegliere (A-01). Prima di una distribuzione pubblica conviene registrare anche lo strumento usato e le sue condizioni.

## Librerie elencate ma non usate

`Cargo.lock` nomina anche librerie per altri sistemi o per funzioni spente. Non vengono compilate in NOVA OS.

| Componente | Versione | Motivo |
|---|---|---|
| `anstyle-wincon` | 3.0.12 | Solo Windows |
| `cc` | 1.16.0 | Funzione facoltativa spenta |
| `defmt` | 1.2.0 | Funzione facoltativa spenta |
| `defmt-macros` | 1.2.0 | Funzione facoltativa spenta |
| `defmt-parser` | 1.1.0 | Funzione facoltativa spenta |
| `errno` | 0.3.15 | Solo altri sistemi |
| `fiat-crypto` | 0.3.0 | Funzione facoltativa spenta |
| `find-msvc-tools` | 0.1.18 | Funzione facoltativa spenta |
| `getrandom` | 0.2.17 | Funzione facoltativa spenta |
| `linux-raw-sys` | 0.12.1 | Solo Linux |
| `once_cell_polyfill` | 1.70.2 | Solo Windows |
| `ring` | 0.17.14 | Funzione facoltativa spenta |
| `rustc-std-workspace-core` | 1.0.1 | Funzione facoltativa spenta |
| `rustix` | 1.1.7 | Solo Linux |
| `serdect` | 0.4.3 | Funzione facoltativa spenta |
| `shlex` | 2.0.1 | Funzione facoltativa spenta |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Solo WASI |
| `windows-link` | 0.101.0 | Solo Windows |
| `windows-sys` | 0.101.0 | Solo Windows |
| `windows-sys` | 0.52.0 | Solo Windows |
| `windows-targets` | 0.52.6 | Solo Windows |
| `windows_aarch64_gnullvm` | 0.52.6 | Solo Windows |
| `windows_aarch64_msvc` | 0.52.6 | Solo Windows |
| `windows_i686_gnu` | 0.52.6 | Solo Windows |
| `windows_i686_gnullvm` | 0.52.6 | Solo Windows |
| `windows_i686_msvc` | 0.52.6 | Solo Windows |
| `windows_x86_64_gnu` | 0.52.6 | Solo Windows |
| `windows_x86_64_gnullvm` | 0.52.6 | Solo Windows |
| `windows_x86_64_msvc` | 0.52.6 | Solo Windows |

## Strumenti di sviluppo

Gli strumenti installati sul computer sono nel [registro degli strumenti](../docs/development/strumenti.md). Vanno distinti dai componenti distribuiti con il sistema, perché gli obblighi possono essere diversi. Qui si registrano quelli usati solo dalla CI.

| Strumento | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Verificato il |
|---|---|---|---|---|---|
| `actions/checkout` | 7.0.1, fissata per commit | MIT | https://github.com/actions/checkout | Scarica il repository nella CI | 26 dicembre 2026 |

## Aggiungere una voce

La voce si aggiunge nella stessa pull request che introduce il componente, dopo aver verificato:

- la licenza nel sorgente ufficiale della versione usata, non solo nei metadati del pacchetto;
- le condizioni di redistribuzione e gli avvisi di copyright da conservare;
- la provenienza, la manutenzione e le vulnerabilità note;
- le dipendenze transitive;
- per il firmware, le condizioni specifiche del file distribuito.

Un componente con licenza assente, incerta o con obblighi rilevanti richiede l'approvazione del responsabile del progetto prima dell'integrazione.

`cargo nova check` non riesce se una libreria di un `Cargo.lock` manca da questo inventario. `cargo nova dependencies` controlla le licenze dichiarate, la provenienza e le vulnerabilità note, con le regole di `deny.toml`.

Resta da valutare una distinta dei componenti (SBOM) in un formato standard, come previsto dalla REV11.
