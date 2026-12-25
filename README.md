# NOVA OS

NOVA OS è il progetto di un sistema operativo desktop originale, scritto principalmente in Rust, con kernel ibrido e modulare. Le architetture previste sono x86-64, da cui si parte, e ARM64.

## Stato attuale

**Il progetto è nella Fase 0: fondazioni e ambiente di sviluppo.** Esiste una specifica, non ancora un sistema operativo.

| Area | Stato |
|---|---|
| Specifica (REV13) | Redatta; diverse decisioni sono ancora aperte |
| Documentazione di base | Questo insieme di documenti |
| Toolchain, script e CI | Non ancora presenti |
| Avvio in QEMU | Non ancora realizzato |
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

La guida per preparare l'ambiente su Windows e WSL2 e i comandi di build e test saranno aggiunti nel corso della Fase 0.

## Documenti

| Documento | Contenuto |
|---|---|
| [CLAUDE.md](CLAUDE.md) | Istruzioni per lo sviluppo con Claude Code |
| [Registro delle decisioni](docs/decisions/README.md) | Decisioni approvate, proposte e punti aperti |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Branch, commit e revisione |
| [SECURITY.md](SECURITY.md) | Regole di sicurezza del repository |
| [Inventario delle licenze](LICENSES/README.md) | Dipendenze, strumenti e relative licenze |

## Licenza

La licenza di NOVA OS non è ancora stata scelta. Finché non lo sarà, il repository non concede permessi di riutilizzo del codice o dei documenti.
