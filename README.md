# NOVA OS

NOVA OS è il progetto di un sistema operativo desktop originale, scritto principalmente in Rust, con kernel ibrido e modulare. Le architetture previste sono x86-64, da cui si parte, e ARM64.

## Stato attuale

**Il progetto è nella Fase 0: fondazioni e ambiente di sviluppo.** Esiste una specifica, non ancora un sistema operativo.

| Area | Stato |
|---|---|
| Specifica (REV13) | Redatta; diverse decisioni sono ancora aperte |
| Ambiente di sviluppo | Guida Windows/WSL2, script e toolchain fissata |
| Controlli automatici | CI con formattazione, clippy e test |
| QEMU | Si avvia solo il firmware OVMF, non ancora un componente NOVA |
| Kernel, driver, desktop, applicazioni | Non iniziati |

Una funzione viene indicata come implementata solo quando esistono codice reale, test pertinenti e una verifica documentata.

## Obiettivi

- Un desktop moderno e accessibile, con identità visiva propria.
- Sicurezza strutturale: processi isolati, privilegi minimi, permessi revocabili.
- Funzioni essenziali disponibili senza account, cloud, AI o connessione.
- Telemetria disattivata per impostazione predefinita.
- Aggiornamenti atomici con possibilità di tornare indietro.
- Applicazioni native e compatibilità progressiva con quelle Linux.

## Come si procede

Lo sviluppo avanza per fasi piccole e verificabili. I primi test si svolgono solo in macchine virtuali: NOVA OS non va installato sul computer principale.

Per iniziare, seguire la [guida per Windows e WSL2](docs/development/ambiente-windows-wsl.md). Poi, dal terminale di Ubuntu:

```sh
cargo nova check   # formattazione, clippy e test
cargo nova vm      # verifica che QEMU avvii il firmware UEFI
```

## Documenti

| Documento | Contenuto |
|---|---|
| [Specifica REV13](NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV13.md) | Riferimento vincolante del progetto |
| [Ambiente Windows/WSL2](docs/development/ambiente-windows-wsl.md) | Preparazione del computer di sviluppo |
| [Build e test](docs/development/build-e-test.md) | Comandi disponibili |
| [Registro degli strumenti](docs/development/strumenti.md) | Versioni, fonti e licenze degli strumenti |
| [CLAUDE.md](CLAUDE.md) | Istruzioni per lo sviluppo con Claude Code |
| [Registro delle decisioni](docs/decisions/README.md) | Decisioni approvate, proposte e punti aperti |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Branch, commit e revisione |
| [SECURITY.md](SECURITY.md) | Regole di sicurezza del repository |
| [Inventario delle licenze](LICENSES/README.md) | Dipendenze e componenti di terze parti |

## Licenza

La licenza di NOVA OS non è ancora stata scelta. Finché non lo sarà, il repository non concede permessi di riutilizzo del codice o dei documenti.
