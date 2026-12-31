# Registro degli strumenti

Strumenti della Fase 0, con fonte, licenza e modalità d'installazione. Le
versioni "provate" vengono da un container Ubuntu 24.04 pulito, il 25 dicembre
2026. La colonna "sul PC" riporta le versioni rilevate su Windows 11 (build
26300) con WSL2, tra il 25 e il 26 dicembre 2026.

Il 31 dicembre 2026 i passaggi 3, 4 e 5 della [guida](ambiente-windows-wsl.md) sono stati ripetuti da zero in
un'Ubuntu 24.04.5 con gli stessi pacchetti di quella per WSL, dal download del repository a `cargo nova desktop`.
Non sono stati ripetuti su Windows.

## Ubuntu 24.04

Fonte: archivio ufficiale Ubuntu, con pacchetti firmati e verificati da `apt`.
Installazione: `scripts/setup-ubuntu.sh`, che usa `sudo apt-get install`.
Verifica: `scripts/check-prereqs.sh`.
Rimozione: `sudo apt-get remove <pacchetto>`.

| Pacchetto | A cosa serve | Versione provata | Sul PC | Licenza principale |
|---|---|---|---|---|
| `ca-certificates` | certificati per HTTPS | `20261130ubuntu0.24.04.1` | 20261130ubuntu0.24.04.1 | MPL-2.0, GPL-2.0-or-later |
| `curl` | download verificati | `8.5.0-2ubuntu10.17` | 8.5.0-2ubuntu10.17 | curl |
| `git` | controllo di versione | `1:2.43.0-1ubuntu7.5` | 2.43.0 | GPL-2.0 |
| `build-essential` | compilatore C e linker (GCC 13) | `12.10ubuntu1` | GCC 13.3.0, Make 4.3 | GPL-3.0-or-later con eccezione runtime (GCC) |
| `qemu-system-x86` | macchina virtuale x86-64 | `1:8.2.2+ds-0ubuntu1.20` | 8.2.2 | GPL-2.0 |
| `qemu-system-gui` | finestra e suono di `cargo nova desktop` | `1:8.2.2+ds-0ubuntu1.20` | non rilevata | GPL-2.0 |
| `ovmf` | firmware UEFI virtuale | `2024.02-2ubuntu0.10` | 2024.02-2ubuntu0.10 | BSD-2-Clause-Patent |
| `qemu-system-arm` | macchina virtuale ARM64 | `1:8.2.2+ds-0ubuntu1.20` | non rilevata | GPL-2.0 |
| `qemu-efi-aarch64` | firmware UEFI virtuale per ARM64 (AAVMF) | `2024.02-2ubuntu0.10` | non rilevata | BSD-2-Clause-Patent |
| `gcc-aarch64-linux-gnu` | linker e libreria C per i programmi di prova Linux ARM64 | `4:13.2.0-7ubuntu1` | non installato | GPL-3.0-or-later con eccezione runtime, `glibc` LGPL-2.1-or-later |
| `gdb` | debugger | `15.1-1ubuntu1~24.04.1` | 15.1 | GPL-3.0-or-later |
| `nasm` | assembler | `2.16.01-1build1` | 2.16.01 | BSD-2-Clause |
| `xorriso` | immagini ISO | `1:1.5.6-1.1ubuntu3` | 1.5.6 | GPL-3.0-or-later |
| `mtools` | immagini FAT | `4.0.43-1build1` | 4.0.43 | GPL-3.0-or-later |
| `e2fsprogs` | crea e controlla filesystem ext4 nelle prove | `1.47.0-2.4~exp1ubuntu4.1` | non rilevata | GPL-2.0 |
| `dosfstools` | crea volumi FAT e li controlla nelle prove | `4.2-1.1build1` | 4.2 | GPL-3.0-or-later |
| `exfatprogs` | controlla nelle prove i volumi exFAT | `1.2.2-1build1` | 1.2.2 | GPL-2.0-or-later |
| `ntfs-3g` | crea volumi NTFS nelle prove | `1:2022.10.3-1.2ubuntu3.2` | 2022.10.3 | GPL-2.0-or-later |
| `cryptsetup-bin` | crea e apre volumi LUKS2 nelle prove di `nova-encrypted-volume` | `2:2.7.0-1ubuntu4.2` | 2.7.0 | GPL-2.0-or-later |
| `alsa-utils` | `aplay` e `arecord`, copiati nel disco di prova dallo scenario `linux-audio` | `1.2.9-1ubuntu5` | non rilevata | GPL-2.0-or-later, libreria LGPL-2.1-or-later |
| `openssl` | chiavi di prova per lo scenario `avvio-protetto` | `3.0.13-0ubuntu3.18` | non rilevata | Apache-2.0 |
| `sbsigntool` | firma per Secure Boot nello stesso scenario | `0.9.4-3.1ubuntu7` | non rilevata | GPL-3.0-or-later con eccezione per OpenSSL |
| `python3-virt-firmware` | scrive le chiavi di prova nelle variabili del firmware virtuale | `24.1.1-2` | non rilevata | GPL-2.0 |

`dosfstools` e `ntfs-3g` sono necessari: senza, `cargo nova check` non riesce. Senza `exfatprogs` manca solo un controllo, senza `alsa-utils` lo scenario `linux-audio`, senza gli ultimi tre `avvio-protetto`, senza `qemu-system-arm` e `qemu-efi-aarch64` gli scenari `arm64-*`, senza `gcc-aarch64-linux-gnu` gli `arm64-linux*`. Questi ultimi scaricano da `ports.ubuntu.com` nove pacchetti di Ubuntu 24.04 per ARM64 (`dash`, `bash`, `coreutils`, `less`, `nano` e librerie), con impronta fissata in `tools/nova-dev/src/ubuntu.rs`: restano in `target/`, non entrano nel sistema né nel repository. Il 27 dicembre 2026 il responsabile del progetto ha autorizzato `alsa-utils` in Ubuntu sul computer di prova, senza modifiche a Windows, firmware o hardware.

`attr` serve solo a ricreare il volume NTFS di prova, già presente nel repository.

`e2fsprogs` fa già parte di Ubuntu: lo script non lo installa. mtools crea l'immagine FAT di `cargo nova image`. NASM e xorriso non sono ancora usati dal progetto.

Le versioni dei pacchetti non sono bloccate: Ubuntu conserva di norma solo
l'ultimo aggiornamento, e fissarle escluderebbe le correzioni di sicurezza.
È fissata la release 24.04, che mantiene le stesse versioni principali.

## Rust

| Strumento | Versione | Fonte | Installazione | Sul PC | Licenza |
|---|---|---|---|---|---|
| `rustup` | 1.29.4 | `static.rust-lang.org`, SHA-256 fissato nello script | `scripts/setup-ubuntu.sh`, nella home | 1.29.4 | MIT o Apache-2.0 |
| Rust, Cargo, rustfmt, clippy | quella in `rust-toolchain.toml` | `static.rust-lang.org`, tramite rustup | `rustup toolchain install` | Rust e Cargo 1.100.1 | MIT o Apache-2.0 |
| `cargo-deny`, facoltativo | 0.22.3 | crates.io | `cargo install --locked cargo-deny --version 0.22.3`, nella home | non installato | MIT o Apache-2.0 |

Verifica: `scripts/check-prereqs.sh`. Rimozione: `rustup self uninstall`.
`rust-toolchain.toml` include i target `x86_64-unknown-uefi` (dalla Fase 1), `aarch64-unknown-uefi` (dalla Fase 18), `x86_64-unknown-none` (dalla Fase 2), `x86_64-unknown-linux-musl` (dalla Fase 14B) `aarch64-unknown-none-softfloat`, `aarch64-unknown-linux-musl` e `aarch64-unknown-linux-gnu` (per la Fase 18), scaricati dalla stessa fonte. Quelli `musl` contengono la libreria C `musl` (licenza MIT): finisce solo nei programmi di prova per Linux, non nel sistema.

Gli scenari `linux-audio`, `linux-comandi` e `linux-strumenti` copiano nel disco di prova i [programmi di Ubuntu elencati](../compat/programmi-provati.md). `linux-dinamico`, `linux-pacchetti`, `linux-rete`, `linux-segnali`, `linux-shell` e `linux-thread` copiano dal computer nel disco di prova `glibc` e `libgcc`, la shell `dash` e i comandi `cat`, `tr`, `wc` e `head`, già presenti in Ubuntu 24.04. Restano nella cartella temporanea della prova e non si distribuiscono.
`rustup` aggiunge la cartella di Cargo al `PATH` nei file di avvio della shell.

## Windows

| Strumento | Fonte | Installazione | Sul PC | Licenza |
|---|---|---|---|---|
| WSL2 | Microsoft | `wsl --install`, come amministratore | 2.3.24.0, già presente | MIT (kernel Linux: GPL-2.0) |
| Ubuntu 24.04 | Canonical | `winget install --id Canonical.Ubuntu.2404`, oppure `wsl --install -d Ubuntu-24.04` | 24.04 LTS | varie, per pacchetto |
| Visual Studio Code | Microsoft, `winget` | per utente, senza amministratore | 1.142.0, già presente | licenza Microsoft, gratuita |
| Estensione WSL, `ms-vscode-remote.remote-wsl` | Marketplace, editore Microsoft | `code --install-extension` su Windows | 1.104.7 | licenza Microsoft, gratuita |
| Estensione `rust-lang.rust-analyzer` | Marketplace, editore rust-lang | `code --install-extension` in WSL | 0.3.3113 | MIT o Apache-2.0 |

Verifica: `scripts/check-prereqs.ps1`. rust-analyzer si controlla dal terminale
di Ubuntu con `code --list-extensions`.

## Grafica

Servono solo a chi rigenera logo, sfondi o mockup in `docs/design/`. Non entrano
nel sistema e non sono installati sul PC: sono stati usati in un container Linux
il 26 dicembre 2026.

| Strumento | Versione | Fonte | A cosa serve | Licenza |
|---|---|---|---|---|
| Python | 3.13 | Python Software Foundation | script in `scripts/design/`, sola libreria standard | PSF-2.0 |
| resvg | 0.51.0 | crates.io, `cargo install resvg --version 0.51.0 --locked` | esportazione del marchio | MIT o Apache-2.0 |
| Node.js | 22.24.0 | nodejs.org | esecuzione del generatore di mockup | MIT |
| Playwright con Chromium | 1.63.0 | npm, `playwright` | cattura dei mockup | Apache-2.0 (Chromium: BSD-3-Clause e altre) |
| Noto Sans variabile | pacchetto 6.0.0 | npm, `@fontsource-variable/noto-sans` | testo dei mockup e, convertito, dell'interfaccia in `graphics/nova-renderer/assets` | OFL-1.1 |
| Noto Sans CJK variabile | 2.004 | GitHub, `notofonts/noto-cjk`, etichetta `Sans2.004`, impronte SHA-256 in `tools/nova-dev/src/writings.rs` | scenario `scritture`: scaricato in `target/nova/caratteri`, mai nel repository | OFL-1.1 |
| fontTools | 4.69.1 | PyPI | contorni del logo e conversione del font del prototipo | MIT |
| Pillow | 13.0.0 | pacchetto Python | conversione in JPEG di sfondi e mockup | MIT-CMU |
| skia-pathops | 0.9.2 | PyPI | usato una volta per i contorni del logo | BSD-3-Clause |

## Aggiornamenti

1. Aggiornare `rustup` cambiando insieme versione e SHA-256 in `scripts/setup-ubuntu.sh`.
2. Aggiornare Rust solo tramite `rust-toolchain.toml`, con una modifica dedicata.
3. Ripetere `scripts/check-prereqs.sh` e aggiornare questo registro.
