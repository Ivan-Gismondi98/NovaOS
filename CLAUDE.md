# NOVA OS — Istruzioni principali per Claude Code

## 1. Identità del progetto

Stai lavorando a NOVA OS, un sistema operativo desktop originale, progettato principalmente in Rust.

La specifica tecnica completa e vincolante del progetto è:

`NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV20.md`

## 2. Regola fondamentale

Prima di iniziare qualsiasi attività:

- Leggi integralmente la specifica principale.
- Consulta le sezioni pertinenti prima di modificare o creare componenti.
- Rispetta tutte le decisioni già approvate.
- Non inventare decisioni architetturali e non considerare approvate le proposte ancora aperte.
- Se trovi contraddizioni o requisiti incompleti, segnalali prima di procedere.

## 3. Sviluppo progressivo

Non tentare di costruire tutto il sistema operativo in una sola volta.

Segui la roadmap della specifica, procedendo per fasi e attività verificabili.

Per ogni fase:

1. Analizza i requisiti.
2. Definisci i passaggi tecnici.
3. Implementa un obiettivo circoscritto.
4. Compila il progetto.
5. Esegui i test pertinenti.
6. Verifica il risultato.
7. Documenta file modificati, risultati, problemi e attività successive.

Non dichiarare completata una funzionalità che non è stata implementata e verificata.

## 4. Protezione della specifica e della documentazione

Non cancellare, sovrascrivere o modificare distruttivamente le revisioni precedenti della specifica.

Ogni nuova revisione deve essere aggiunta come nuovo file, mantenendo integralmente il contenuto della revisione precedente.

Non eliminare codice, documentazione o configurazioni esistenti senza averne prima valutato le conseguenze.

## 5. Strumenti e dipendenze

Se manca un linguaggio, compilatore, SDK, libreria, framework, debugger, programma o strumento necessario:

- Identifica ciò che manca.
- Verifica provenienza, licenza, compatibilità e versione.
- Installa e configura autonomamente gli strumenti quando l'operazione è sicura, autorizzata e reversibile.
- Registra le versioni e le modalità di installazione.
- Verifica che gli strumenti funzionino.

Chiedi prima l'autorizzazione per operazioni amministrative o globali, modifiche al sistema Windows, firmware, Secure Boot, partizioni, bootloader, driver host, acquisti, servizi cloud, invio di dati esterni o operazioni irreversibili.

Non aggirare mai le protezioni o i permessi.

## 6. Sicurezza

La sicurezza è un requisito architetturale fondamentale.

Non introdurre accessi privilegiati non necessari, disattivare protezioni per far funzionare un test o esporre credenziali e segreti.

Usa ambienti virtualizzati e QEMU per le prime fasi. Non modificare il bootloader, le partizioni o il firmware del computer principale senza autorizzazione esplicita.

## 7. Comunicazione e report

Al termine di ogni attività, comunica:

- Obiettivo svolto.
- File creati e modificati.
- Funzionalità implementate.
- Comandi di compilazione e test eseguiti.
- Risultati effettivi.
- Problemi ancora aperti.
- Prossimo passaggio consigliato.

Scrivi in italiano, con spiegazioni comprensibili e dettagli tecnici sufficienti.

## 8. Priorità iniziale

Inizia esclusivamente dalla Fase 0 della roadmap: analisi del repository, verifica dell'ambiente, configurazione della toolchain e preparazione delle basi del progetto.

Non iniziare ancora a implementare il kernel completo.

Prima di apportare modifiche sostanziali, presenta il piano di lavoro e attendi conferma.

---

# Riferimenti operativi

Questa parte integra le istruzioni qui sopra senza sostituirle. "DO" indica il "Documento operativo per Claude Code", contenuto nella specifica.

## Dove trovare le regole

| Tema | Fonte |
|---|---|
| Regole inderogabili | Specifica, cap. 0.1; DO, cap. 2 |
| Ciclo di lavoro per fase | DO, cap. 5 |
| Fase 0: obiettivi, deliverable, criteri di accettazione | DO, cap. 6 |
| Decisioni aperte | DO, cap. 8; [`docs/decisions/README.md`](docs/decisions/README.md) |
| Licenze e governance | REV11; [`LICENSES/README.md`](LICENSES/README.md) |
| Installazione di strumenti | REV13, cap. 2-6 |
| Build, test e avvio VM | [`docs/development/build-e-test.md`](docs/development/build-e-test.md) |
| Ambiente e strumenti | [`ambiente-windows-wsl.md`](docs/development/ambiente-windows-wsl.md), [`strumenti.md`](docs/development/strumenti.md) |
| Interfaccia, temi e marchio | REV8 e REV14; [`docs/design/README.md`](docs/design/README.md) |
| Applicazioni: linguaggio e nomi | REV15 |
| Libreria standard e compatibilità Linux nella roadmap | REV16 |
| Clic, gesti, profili ed Edit Mode | REV17 e REV19, cap. 3; [`NOVA_INTERACTION_ENGINE.md`](docs/design/NOVA_INTERACTION_ENGINE.md) |
| Suoni di sistema e NOVA Sound Manager | REV18; [`suoni-di-sistema.md`](docs/audio/suoni-di-sistema.md) |
| Edizioni Light, Pro e AI Integrated, prestazioni, pressione della memoria | REV19, cap. 4-7 e Allegato A |
| Browser, copie di sicurezza, criteri del desktop, controlli in locale e README | REV20, cap. 2 |
| Sicurezza del repository | [`SECURITY.md`](SECURITY.md) |
| Branch, commit, revisione, README | [`CONTRIBUTING.md`](CONTRIBUTING.md) |

La specifica è nella radice del repository. Gli altri documenti ne sono sintesi e non la sostituiscono.

Prima di ogni pull request eseguire `cargo nova check`.

## README a ogni pull request

Regola permanente del responsabile del progetto, 26 dicembre 2026: ogni pull request completata aggiorna il [README](README.md), con un'immagine o una descrizione, e la statistica di avanzamento.

- Modificare solo la sezione della propria area, tra `<!-- area: nome -->` e `<!-- fine area: nome -->`.
- Scrivere solo ciò che esiste ed è provato, distinguendo QEMU da computer fisico.
- Se cambia qualcosa di visibile, aggiungere o sostituire una schermata reale.
- Aggiornare le voci in [`docs/avanzamento.md`](docs/avanzamento.md) ed eseguire `cargo nova progress`. Mai scrivere le percentuali a mano. Se si scopre un lavoro mancante, aggiungere la voce anche se la percentuale scende.
- Aree, immagini e parti comuni: [`CONTRIBUTING.md`](CONTRIBUTING.md#readme).

## Precedenze

1. Decisioni approvate nella specifica.
2. Decisioni aperte: non sceglierle; proporre alternative e attendere l'approvazione.
3. Scelte implementative reversibili: proporre l'opzione più conservativa e documentarla.
4. Sicurezza e integrità: non aggirarle per ottenere una demo.

Installazioni: la REV13 consente autonomia per quelle sicure e reversibili. Le operazioni amministrative o globali, incluso `sudo` in Ubuntu, richiedono sempre autorizzazione (punto 5).

## Report completo di fine attività

Il DO, cap. 10, estende l'elenco del punto 7. Riportare:

1. Obiettivo affrontato.
2. Analisi iniziale del repository.
3. Decisioni prese e motivazioni.
4. File creati e modificati.
5. Dipendenze aggiunte e licenze.
6. Comandi eseguiti.
7. Risultati reali di test e build.
8. Warning, errori e problemi aperti.
9. Rischi di sicurezza e limiti.
10. Stato dei criteri di accettazione.
11. Prossimo passo proposto.
12. Ciò che non è ancora implementato.
