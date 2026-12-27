# 0154 — RustyMonitor e misura dei programmi

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0009](0009-processi-e-chiamate.md) e [0106](0106-rustyfiles.md)

## Contesto

Chi usa il computer deve capire che cosa lo rallenta e poter fermare un'applicazione che non risponde. Il kernel conosceva già tempo e memoria di ogni gruppo di processi, per farne rispettare i limiti, ma non li comunicava.

## Decisione

- Una chiamata nuova del kernel, **`GetUsage`**, restituisce tempo di processore, pagine in uso, limite e numero di processori.
- Risponde **solo per un handle** con il diritto di lettura: quello di un processo, che misura anche i suoi discendenti, o quello del computer.
- L'handle del computer è un oggetto nuovo che non permette nient'altro. Lo riceve `nova-system`, che lo passa alla sessione e da lì al gestore delle applicazioni.
- **RustyMonitor non riceve handle.** Chiede al gestore delle applicazioni, che gli risponde solo su elenco, uso e arresto delle applicazioni della sessione. Legge i nomi dai manifesti, in cartelle che non può modificare.
- Il gestore distingue un'applicazione **fermata dall'utente** da una che si è interrotta: la prima non produce un avviso.

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si vede | Applicazioni, scrivania e sistema | Un elenco dei singoli servizi serve a chi sviluppa, e direbbe a ogni utente che cosa è in esecuzione |
| Percentuale | Su tutti i processori insieme | La somma non supera mai 100% |
| Intervallo | 2 secondi | Leggibile, e misurare costa poco |
| Arresto | Immediato, dopo una conferma | Serve quando la finestra non risponde. La chiusura normale resta quella dal titolo |
| Applicazioni insieme | 25, prima 30 | Il gestore attende anche i canali di RustyMonitor, e il kernel ne accetta un numero limitato |

## Alternative scartate

- **Una cartella con i dati di tutti i processi, come `/proc`.** Ogni programma potrebbe osservare gli altri: tempi e memoria bastano a ricavarne informazioni riservate.
- **Dare a RustyMonitor gli handle delle applicazioni.** Avrebbe più di quanto gli serve.
- **Riusare `bottom` o `procs`.** Leggono dati propri di altri sistemi e sono pensati per il terminale.

## Verifica

Scenario `servizi` per la chiamata: rifiuti, tempo che cresce mentre un programma lavora, memoria chiesta e restituita. Scenario `monitor` per la finestra e l'arresto di un'applicazione. Le chiamate con valori a caso comprendono la nuova.
