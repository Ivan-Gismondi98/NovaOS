# Build e test

Questa pagina descrive i comandi di sviluppo disponibili oggi. NOVA OS non ha ancora un kernel né un'immagine avviabile: il workspace contiene solo `nova-dev`, lo strumento che esegue controlli, build, test e avvio della VM.

## Requisiti

| Strumento | Versione | Serve per |
|---|---|---|
| Rust | 1.100.1, fissata in `rust-toolchain.toml` | tutti i comandi |
| QEMU | verificato con 8.2.2 (Ubuntu 24.04) | `cargo nova vm` |
| OVMF | verificato con 2024.02 (Ubuntu 24.04) | `cargo nova vm` |

Con `rustup` installato, `rustup toolchain install` eseguito nella cartella del repository scarica la versione di Rust corretta, con rustfmt, clippy e i sorgenti della libreria standard usati da rust-analyzer.

## Comandi

| Comando | Effetto |
|---|---|
| `cargo nova check` | Formattazione, clippy e test, con gli stessi comandi della CI |
| `cargo nova build` | Compila il workspace |
| `cargo nova test` | Esegue i test del workspace |
| `cargo nova vm` | Verifica che QEMU avvii il firmware UEFI |
| `cargo nova help` | Mostra comandi e opzioni |

Prima di aprire una pull request è sufficiente `cargo nova check`. Per correggere la formattazione: `cargo fmt --all`.

I comandi terminano con codice 0 se tutto è riuscito, 1 se un controllo fallisce e 2 se gli argomenti non sono validi.

## Avvio della VM

`cargo nova vm` avvia QEMU in emulazione software, senza finestra, rete o dischi, e osserva la porta seriale. Il comando riesce quando OVMF passa il controllo alla prima voce di avvio (`BdsDxe: starting`), poi chiude QEMU. Se il messaggio non arriva entro 60 secondi, il comando fallisce e mostra le ultime righe della seriale.

**Che cosa dimostra:** QEMU e il firmware funzionano. Nessun componente di NOVA OS viene avviato.

I percorsi predefiniti sono quelli del pacchetto `ovmf` di Ubuntu 24.04. Altrove si indicano i due file, che devono provenire dalla stessa build:

```sh
cargo nova vm --ovmf-code <file> --ovmf-vars <file>
```

In alternativa si usano le variabili `NOVA_OVMF_CODE` e `NOVA_OVMF_VARS`. `NOVA_QEMU` indica un eseguibile di QEMU diverso da `qemu-system-x86_64`. Il file delle variabili viene copiato in una cartella temporanea e l'originale non cambia.

## CI

Il workflow `.github/workflows/ci.yml` esegue formattazione, clippy e test su Ubuntu 24.04 a ogni pull request e a ogni modifica di `main`. Non avvia QEMU: i test usano un sostituto, mentre la prova con il firmware reale si esegue in locale.

## Aggiornare la toolchain

Si modifica `channel` in `rust-toolchain.toml` con una pull request dedicata, insieme a `rust-version` in `Cargo.toml` e alla tabella dei requisiti, dopo aver eseguito `cargo nova check` e `cargo nova vm`.
