# Build e test

Questa pagina descrive i comandi di sviluppo disponibili oggi. NOVA OS non ha ancora un kernel. Il workspace contiene due crate:

- `boot/nova-uefi-app`: programma UEFI di prova, che scrive un messaggio e spegne la macchina virtuale;
- `tools/nova-dev`: strumento che esegue controlli, build, test, creazione dell'immagine e avvio della VM.

## Requisiti

| Strumento | Versione | Serve per |
|---|---|---|
| Rust | 1.100.1, fissata in `rust-toolchain.toml` | tutti i comandi |
| QEMU | verificato con 8.2.2 (Ubuntu 24.04) | `cargo nova run`, `cargo nova vm` |
| OVMF | verificato con 2024.02 (Ubuntu 24.04) | `cargo nova run`, `cargo nova vm` |
| mtools | verificato con 4.0.43 (Ubuntu 24.04) | `cargo nova image`, `cargo nova run` |

Con `rustup` installato, `rustup toolchain install` eseguito nella cartella del repository scarica la versione di Rust corretta, con rustfmt, clippy, il target UEFI e i sorgenti della libreria standard usati da rust-analyzer.

## Comandi

| Comando | Effetto |
|---|---|
| `cargo nova check` | Formattazione, clippy e test, con gli stessi comandi della CI |
| `cargo nova build` | Compila lo strumento e il programma UEFI |
| `cargo nova test` | Esegue i test che girano su Linux |
| `cargo nova image` | Crea `target/nova/nova-uefi.img` con il programma UEFI |
| `cargo nova run` | Crea l'immagine, la avvia in QEMU e controlla i messaggi |
| `cargo nova vm` | Verifica che QEMU avvii il solo firmware UEFI |
| `cargo nova help` | Mostra comandi e opzioni |

Prima di aprire una pull request è sufficiente `cargo nova check`. Per correggere la formattazione: `cargo fmt --all`.

I comandi terminano con codice 0 se tutto è riuscito, 1 se un controllo fallisce e 2 se gli argomenti non sono validi.

I comandi Cargo generici, come `cargo build --workspace`, non funzionano sull'intero workspace: il programma UEFI si compila solo per `x86_64-unknown-uefi`. `cargo nova` usa per ogni crate il target corretto.

## Avvio di NOVA OS in QEMU

`cargo nova run` ripete tutta la catena senza interventi manuali:

1. compila `boot/nova-uefi-app` in un eseguibile EFI per x86-64;
2. crea un volume FAT32 da 64 MiB con il programma in `EFI/BOOT/BOOTX64.EFI`, il percorso che il firmware cerca sui supporti senza voci di avvio;
3. avvia QEMU con OVMF e con l'immagine in sola lettura, senza finestra né rete;
4. attende che la macchina si spenga e controlla la seriale.

Il risultato atteso sulla seriale è:

```text
NOVA OS 0.0.0
Programma UEFI di prova, nessun kernel presente
NOVA OS: prova di avvio completata
```

La prova riesce solo se compaiono la prima e l'ultima riga e QEMU termina senza errori. Se la macchina non si spegne entro 60 secondi, il comando fallisce. Il log completo resta in `target/nova/nova-uefi.log`, anche in caso di errore.

`cargo nova run --image <file>` avvia un'immagine già pronta e scrive il log accanto a essa, con estensione `.log`.

**Che cosa dimostra:** il firmware trova ed esegue codice NOVA. Il programma non è il kernel e non è un bootloader. L'immagine non ha partizioni, non è firmata per Secure Boot e non va copiata su dischi o chiavette.

### Se la prova non riesce

| Sintomo nella seriale | Causa probabile |
|---|---|
| `failed to load Boot0001 ... Not Found`, poi `Shell>` | Manca `EFI/BOOT/BOOTX64.EFI`, oppure il file non è valido |
| `[PANIC]` seguito da un file e una riga | Errore nel programma UEFI: il messaggio indica il punto. La macchina si spegne dopo 10 secondi |
| Nessun testo | Il firmware non è partito: provare `cargo nova vm` |

Per vedere il contenuto dell'immagine: `mdir -/ -i target/nova/nova-uefi.img ::/`.

Il debug con GDB non è ancora configurato: il target UEFI produce simboli in formato PDB. Per ora ci si basa sui messaggi della seriale.

## Avvio del solo firmware

`cargo nova vm` avvia QEMU in emulazione software, senza finestra, rete o dischi, e osserva la porta seriale. Il comando riesce quando OVMF passa il controllo alla prima voce di avvio (`BdsDxe: starting`), poi chiude QEMU. Se il messaggio non arriva entro 60 secondi, il comando fallisce e mostra le ultime righe della seriale.

**Che cosa dimostra:** QEMU e il firmware funzionano. Nessun componente di NOVA OS viene avviato.

I percorsi predefiniti sono quelli del pacchetto `ovmf` di Ubuntu 24.04. Altrove si indicano i due file, che devono provenire dalla stessa build:

```sh
cargo nova vm --ovmf-code <file> --ovmf-vars <file>
```

Le stesse opzioni valgono per `cargo nova run`. In alternativa si usano le variabili `NOVA_OVMF_CODE` e `NOVA_OVMF_VARS`. `NOVA_QEMU` indica un eseguibile di QEMU diverso da `qemu-system-x86_64`. Il file delle variabili viene copiato in una cartella temporanea e l'originale non cambia.

## CI

Il workflow `.github/workflows/ci.yml` si esegue su Ubuntu 24.04 a ogni pull request e a ogni modifica di `main`, con due lavori:

- formattazione, clippy e test, con un sostituto di QEMU;
- avvio reale del programma UEFI con `cargo nova run`, seguito dalla controprova con un'immagine vuota, che deve fallire.

## Aggiornare la toolchain

Si modifica `channel` in `rust-toolchain.toml` con una pull request dedicata, insieme a `rust-version` in `Cargo.toml` e alla tabella dei requisiti, dopo aver eseguito `cargo nova check` e `cargo nova run`.
