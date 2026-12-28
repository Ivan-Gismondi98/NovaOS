# Componenti della voce

`voice/nova-voice` è il programma che dice le frasi del lettore dello schermo. Usa eSpeak NG, con licenza GPL-3.0-or-later, ed è separato dagli altri proprio per questo. Il [supporto di installazione](../docs/boot/supporto.md#lettore-dello-schermo) ne contiene una versione con i dati della lingua al suo interno, `nova-voice-medium`. Le librerie arrivano da crates.io, senza modifiche; versioni e impronte sono in `voice/nova-voice/Cargo.lock`. Verificato il 27 dicembre 2026.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso |
|---|---|---|---|---|
| `espeak-ng` | 0.3.0 | **GPL-3.0-or-later** | https://github.com/eugenehp/espeak-ng-rs | Dal testo al suono |
| `espeak-ng-data-dict-it` | 0.3.0 | **GPL-3.0-or-later** | https://github.com/eugenehp/espeak-ng-rs | Pronuncia dell'italiano, copiata nel volume del sistema |
| `espeak-ng-data-phonemes` | 0.3.0 | **GPL-3.0-or-later** | https://github.com/eugenehp/espeak-ng-rs | Suoni della voce, copiati nel volume del sistema |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | Collegato |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if | Collegato |
| `dlmalloc` | 0.2.14 | MIT OR Apache-2.0 | https://github.com/alexcrichton/dlmalloc-rs | Collegato |
| `libc` | 0.2.192 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | Richiesto da `dlmalloc` su altri sistemi |
| `proc-macro2` | 1.0.112 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 | Solo compilazione |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote | Solo compilazione |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn | Solo compilazione |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Collegato |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror | Solo compilazione |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident | Solo compilazione |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Richiesto da `dlmalloc` su Windows |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs | Richiesto da `dlmalloc` su Windows |

## Che cosa comporta la GPL

Chi riceve NOVA OS riceve anche questo programma: deve poterne avere il sorgente completo, comprese le parti di NOVA OS collegate al suo interno, con il [testo della licenza](../voice/nova-voice/LICENSE). Sono `nova-abi`, `nova-rt`, `nova-service`, `nova-supervision`, `nova-audit-log`, `nova-screen-reader`, `nova-display-protocol`, `nova-audio-client`, `nova-audio-protocol`, `nova-sound`, `nova-sound-port`, per il supporto `nova-vfs`, `nova-file-protocol` e `nova-file-server` e, tramite la libreria standard, `nova-program` e `nova-net-client`. La licenza che si sceglierà per NOVA OS (A-01) deve quindi permetterlo almeno per queste: MIT, Apache-2.0, MPL-2.0 e GPL-3.0 lo permettono.

Gli altri programmi comunicano con la voce solo con messaggi e non contengono codice di eSpeak NG. Oggi il sistema non viene distribuito.

La versione 0.4.0 di `espeak-ng`, uscita il 25 dicembre 2026, dichiara MIT OR Apache-2.0 per il codice e GPL per i dati. È una traduzione di un programma distribuito con la GPL, e non è chiaro chi abbia autorizzato il cambiamento: si usa la 0.3.0 e si seguono le regole della GPL.
