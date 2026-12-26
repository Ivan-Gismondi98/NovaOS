# Preparare l'ambiente su Windows con WSL2

Questa guida porta un PC Windows a compilare e provare il progetto dentro
Ubuntu 24.04 su WSL2. Per ora la macchina virtuale avvia un kernel
minimo, che scrive un messaggio e si ferma: non esiste ancora un sistema operativo.

Non serve modificare partizioni, bootloader o Secure Boot. Se la
virtualizzazione è disattivata nel firmware del PC, fermati e valuta il
passaggio a parte: la guida non lo comprende.

| Passaggio | Privilegi |
|---|---|
| 1. WSL2 e Ubuntu | amministratore di Windows, con riavvio, solo se WSL manca |
| 2. Visual Studio Code | nessuno, con l'installazione per utente |
| 3. Repository | nessuno |
| 4. Strumenti in Ubuntu | `sudo` per i pacchetti; nessuno per Rust |
| 5. Verifica | nessuno |

## Requisiti

- Windows 11, oppure Windows 10 versione 2004 (build 19041) o successiva, a 64 bit su x86-64.
- Circa 5 GB liberi: è una stima, da correggere con la prima installazione reale.
- Connessione a Internet durante l'installazione.

## 1. WSL2 e Ubuntu 24.04

Guarda prima cosa c'è già, in PowerShell:

```powershell
wsl --list --verbose
```

Se compare `Ubuntu-24.04` con `VERSION` 2, vai al passaggio 2. Se Windows
propone di installare WSL, annulla con Ctrl+C e prosegui qui.

**Se WSL manca**, apri PowerShell come amministratore, installalo senza
distribuzione e riavvia se richiesto:

```powershell
wsl --install --no-distribution
```

**Se manca Ubuntu 24.04**, controlla se il catalogo la offre:

```powershell
wsl --list --online
```

Se compare il nome `Ubuntu-24.04`:

```powershell
wsl --install -d Ubuntu-24.04
```

Con alcune versioni di WSL il catalogo mostra solo `Ubuntu`. In quel caso usa il
pacchetto di Canonical; `winget` mostra i termini da accettare:

```powershell
winget install --id Canonical.Ubuntu.2404 --exact --source winget
```

Poi apri "Ubuntu 24.04 LTS" dal menu Start. Al primo avvio Ubuntu chiede un nome utente e una
password: valgono solo dentro Ubuntu e servono per `sudo`. Sono scelte
personali, da non annotare nel repository.

- Non installare la voce `Ubuntu` senza numero: è la LTS più recente, oggi la
  26.04, mentre gli script richiedono la 24.04.
- Con Docker Desktop la distribuzione predefinita può essere `docker-desktop`:
  indica sempre `-d Ubuntu-24.04` quando apri Ubuntu.
- Se la distribuzione usa WSL1, convertila con `wsl --set-version Ubuntu-24.04 2`.

Riferimento: [Installare WSL](https://learn.microsoft.com/en-us/windows/wsl/install).

## 2. Visual Studio Code

VS Code si installa su Windows, non dentro Ubuntu. In PowerShell, senza
privilegi di amministratore:

```powershell
winget install --id Microsoft.VisualStudioCode --exact --scope user
```

Apri un nuovo terminale e aggiungi l'estensione WSL di Microsoft:

```powershell
code --install-extension ms-vscode-remote.remote-wsl
```

Riferimento: [Sviluppare in WSL](https://code.visualstudio.com/docs/remote/wsl).

## 3. Repository

Da qui i comandi si eseguono nel terminale di Ubuntu (`wsl -d Ubuntu-24.04`).
Tieni il repository nella home di Ubuntu, non sotto `/mnt/c`: le build sono più
veloci e i permessi dei file restano corretti.

Se il repository è privato, serve una chiave SSH collegata al tuo account GitHub:

```bash
ssh-keygen -t ed25519
cat ~/.ssh/id_ed25519.pub
```

Aggiungi la chiave **pubblica** in [GitHub, SSH keys](https://github.com/settings/keys).
La chiave privata resta sul tuo computer. Poi:

```bash
cd ~
git clone git@github.com:Ivan-Gismondi98/NovaOS.git
cd NovaOS
```

## 4. Strumenti in Ubuntu

Controlla cosa manca; il comando non modifica nulla:

```bash
scripts/check-prereqs.sh
```

Guarda cosa verrebbe installato, poi installa:

```bash
scripts/setup-ubuntu.sh --dry-run
scripts/setup-ubuntu.sh
```

Lo script chiede conferma prima di ognuno di questi passaggi:

1. i pacchetti Ubuntu elencati in `scripts/pacchetti-ubuntu.txt`, con `sudo apt-get`;
2. `rustup`, scaricato dal sito ufficiale e verificato con SHA-256, nella tua home;
3. la versione di Rust indicata in `rust-toolchain.toml`.

Apri un nuovo terminale al termine, così Cargo entra nel `PATH`. Poi installa
l'estensione Rust dentro WSL e apri il progetto:

```bash
code --install-extension rust-lang.rust-analyzer
code .
```

## 5. Verifica

```bash
scripts/check-prereqs.sh
script="$(wslpath -w scripts/check-prereqs.ps1)"
(cd /mnt/c && powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$script")
```

Il secondo comando controlla la parte Windows. `Bypass` vale solo per quella
esecuzione e non cambia le impostazioni di Windows: serve perché lo script si
trova nel disco di Ubuntu, che Windows considera un percorso di rete. Si parte
da `/mnt/c` per evitare avvisi sui percorsi UNC.

Quando entrambi indicano che l'ambiente è pronto, prova il progetto:

```bash
cargo nova check
cargo nova run
```

`run` riesce quando il kernel minimo parte dentro QEMU e conclude la prova. Gli altri comandi sono
descritti in [build-e-test.md](build-e-test.md).

Riporta le versioni trovate in [strumenti.md](strumenti.md).

## Problemi frequenti

| Sintomo | Cosa fare |
|---|---|
| `wsl --install` segnala che la virtualizzazione è disattivata | Richiede una modifica al firmware del PC: fermati e valutala a parte. |
| `cargo` o `rustup` non trovato | Apri un nuovo terminale, oppure esegui `. "$HOME/.cargo/env"`. |
| `wsl` apre un ambiente senza `apt` o `git` | Stai usando un'altra distribuzione: apri `wsl -d Ubuntu-24.04`. |
| `code` non trovato in Ubuntu | Riapri il terminale; verifica che VS Code sia installato con l'opzione che lo aggiunge al `PATH`. |
| Avviso "KVM non accessibile" | Non blocca nulla. Per attivarlo vedi "Accelerazione KVM". |
| Un programma risulta mancante ma su Windows c'è | È corretto: serve la versione installata dentro Ubuntu. |

## Accelerazione KVM (facoltativa)

Senza KVM QEMU usa l'emulazione software, sufficiente per le prove attuali. Se
`/dev/kvm` esiste, puoi dare l'accesso al tuo utente di Ubuntu:

```bash
sudo usermod -aG kvm "$USER"
```

Chiudi Ubuntu con `wsl --terminate Ubuntu-24.04` da PowerShell e riaprilo. Per
annullare: `sudo gpasswd -d "$USER" kvm`.

Le prove usano KVM solo se lo chiedi: `cargo nova scenarios --kvm`.

## Rimozione

- **Rust:** `rustup self uninstall`.
- **Pacchetti Ubuntu:** `sudo apt-get remove <pacchetto>`. Alcuni, come `git` e
  `curl`, possono servire ad altro: valuta caso per caso.
- **VS Code:** da Impostazioni di Windows, App installate.
- **Ubuntu:** `wsl --unregister Ubuntu-24.04`. **Cancella in modo definitivo
  tutti i file della distribuzione**: prima salva altrove ciò che ti serve. Se
  l'hai installata con `winget`, poi esegui
  `winget uninstall --id Canonical.Ubuntu.2404`.
