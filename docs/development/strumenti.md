# Registro degli strumenti

Strumenti della Fase 0, con fonte, licenza e modalità d'installazione. Le
versioni "provate" vengono da un container Ubuntu 24.04 pulito, il 25 dicembre
2026. La colonna "sul PC" riporta le versioni rilevate su Windows 11 (build
26300) con WSL2, tra il 25 e il 26 dicembre 2026. "Installato" indica che la
versione esatta non è stata rilevata.

## Ubuntu 24.04

Fonte: archivio ufficiale Ubuntu, con pacchetti firmati e verificati da `apt`.
Installazione: `scripts/setup-ubuntu.sh`, che usa `sudo apt-get install`.
Verifica: `scripts/check-prereqs.sh`.
Rimozione: `sudo apt-get remove <pacchetto>`.

| Pacchetto | A cosa serve | Versione provata | Sul PC | Licenza principale |
|---|---|---|---|---|
| `ca-certificates` | certificati per HTTPS | `20261130ubuntu0.24.04.1` | installato | MPL-2.0, GPL-2.0-or-later |
| `curl` | download verificati | `8.5.0-2ubuntu10.17` | installato | curl |
| `git` | controllo di versione | `1:2.43.0-1ubuntu7.5` | 2.43.0 | GPL-2.0 |
| `build-essential` | compilatore C e linker (GCC 13) | `12.10ubuntu1` | GCC 13.3.0, Make 4.3 | GPL-3.0-or-later con eccezione runtime (GCC) |
| `qemu-system-x86` | macchina virtuale x86-64 | `1:8.2.2+ds-0ubuntu1.20` | 8.2.2 | GPL-2.0 |
| `ovmf` | firmware UEFI virtuale | `2024.02-2ubuntu0.10` | 2024.02-2ubuntu0.10 | BSD-2-Clause-Patent |
| `gdb` | debugger | `15.1-1ubuntu1~24.04.1` | 15.1 | GPL-3.0-or-later |
| `nasm` | assembler | `2.16.01-1build1` | 2.16.01 | BSD-2-Clause |
| `xorriso` | immagini ISO | `1:1.5.6-1.1ubuntu3` | 1.5.6 | GPL-3.0-or-later |
| `mtools` | immagini FAT | `4.0.43-1build1` | 4.0.43 | GPL-3.0-or-later |

NASM, xorriso e mtools serviranno a generare immagini avviabili dalla Fase 1.

Le versioni dei pacchetti non sono bloccate: Ubuntu conserva di norma solo
l'ultimo aggiornamento, e fissarle escluderebbe le correzioni di sicurezza.
È fissata la release 24.04, che mantiene le stesse versioni principali.

## Rust

| Strumento | Versione | Fonte | Installazione | Sul PC | Licenza |
|---|---|---|---|---|---|
| `rustup` | 1.29.4 | `static.rust-lang.org`, SHA-256 fissato nello script | `scripts/setup-ubuntu.sh`, nella home | 1.29.4 | MIT o Apache-2.0 |
| Rust, Cargo, rustfmt, clippy | quella in `rust-toolchain.toml` | `static.rust-lang.org`, tramite rustup | `rustup toolchain install` | Rust e Cargo 1.100.1 | MIT o Apache-2.0 |

Verifica: `scripts/check-prereqs.sh`. Rimozione: `rustup self uninstall`.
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

## Aggiornamenti

1. Aggiornare `rustup` cambiando insieme versione e SHA-256 in `scripts/setup-ubuntu.sh`.
2. Aggiornare Rust solo tramite `rust-toolchain.toml`, con una modifica dedicata.
3. Ripetere `scripts/check-prereqs.sh` e aggiornare questo registro.
