# 0390 — Pacchetti per più processori

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fasi 14 e 18; [Pacchetti](../apps/pacchetti.md), [Archivi](../apps/archivi.md), [Kit](../development/kit-applicazioni.md), decisioni [0060](0060-formato-dei-pacchetti.md) e [0064](0064-archivi-di-pacchetti.md)

## Contesto

NOVA OS si avvia su x86-64 e su ARM64, ma un pacchetto non diceva per quale processore era. Un'applicazione per l'altro si installava, e poi non si apriva.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Contenuto del pacchetto | **Programmi per un solo processore** | Si scarica solo ciò che serve, e le librerie per Linux occupano molto |
| | Programmi per tutti nello stesso file | Raddoppia scaricamento e spazio sul disco |
| Dove si dichiara | **Nel manifesto, con `processore`** | È firmato, ed è già nell'indice degli archivi |
| | Dedotto dal programma | Con uno script per Linux non si può |
| Se manca | **Vale x86-64** | I pacchetti già esistenti restano validi senza rifarli |
| | È un errore | Tutti i pacchetti andrebbero firmati di nuovo |
| Negli archivi | **Un solo indice, con un pacchetto per ogni processore** | Un solo indirizzo e una sola chiave per chi usa e per chi pubblica |
| | Un archivio per processore | Due indirizzi da spiegare e da tenere aggiornati |

## Decisione

- `processore` vale `x86-64` o `arm64`. Il servizio dei pacchetti rifiuta un'applicazione per un processore diverso, e l'utente legge il motivo.
- Caratteri e modelli linguistici non contengono programmi: valgono per tutti e non possono dichiararne uno.
- In un archivio lo stesso identificativo compare al massimo una volta per processore. Chi lo legge vede solo ciò che può usare, quindi anche ciò che un'applicazione richiede si cerca lì.
- Chi crea un pacchetto riceve un errore se il programma non è per il processore dichiarato.
- Il kit compila per entrambi da qualsiasi computer di sviluppo, dallo stesso progetto: `nova-sdk package --processor arm64`.

## Conseguenze

- Una versione di NOVA OS precedente a questa non conosce `processore`: rifiuta un pacchetto che lo contiene, e l'intero archivio che ne elenca uno. Oggi non esistono archivi pubblicati.
- I due pacchetti di un'applicazione possono avere versioni diverse. Nulla impone di pubblicarli insieme.
- Il kit contiene due librerie standard invece di una.

## Verifica

Test di `nova-app-manifest`, `nova-packages`, `nova-repository` e `nova-sdk`. In QEMU `pacchetti` e `arm64-pacchetti` rifiutano un'applicazione per l'altro processore, `arm64-kit` crea e usa tre applicazioni per ARM64, `arm64-archivio` ne scarica da un archivio che contiene anche quelle per x86-64.
