# 0343 — Sistema completo su ARM64

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; REV16; [decisione 0349](0349-driver-su-arm64.md)

## Contesto

Con i driver disponibili mancavano, su ARM64, il programma iniziale e le applicazioni. Il primo usa solo le librerie del progetto; le applicazioni usano la libreria standard di Rust adattata a NOVA OS, che esisteva solo per x86-64.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Target senza virgola mobile, come kernel e servizi | Un solo target | Il disegno sarebbe molto lento |
| **Target proprio, con i registri vettoriali di base** | Stesse prestazioni che si aspettano le librerie; ogni processore ARM64 li ha | Un secondo file di descrizione |

Per confrontare le immagini con quelle di Linux:

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Rinunciare alle istruzioni vettoriali nelle prove | Immagini identiche | Non si proverebbe ciò che si usa |
| **Ammettere fino a 20 punti diversi di un'unità, solo su ARM64** | Si prova il codice vero | Una differenza minima non si nota |

## Decisione

- Il target delle applicazioni è `aarch64-unknown-nova`. La versione per x86-64 non cambia.
- I dati di ogni thread si raggiungono con il registro `tpidr_el0`, che il kernel già conserva.
- Il codice è uno solo. Le differenze sono nell'ingresso dei programmi, nei dati dei thread e dove si chiede al processore quali istruzioni ha.
- Gli scenari ARM64 usano gli stessi messaggi attesi di quelli x86-64, scritti una volta sola.
- Dove la sospensione manca, il desktop non la offre, come già accadeva.

## Conseguenze

Restano da portare installazione, aggiornamenti e Secure Boot, e da decidere come un pacchetto dichiara le architetture: sono due voci nuove della Fase 18.

Nessun computer ARM64 vero è stato provato. In emulazione i tempi non dicono nulla sulla velocità reale.

## Verifica

I ventuno scenari elencati in [Kernel su ARM64](../kernel/arm64.md#sistema-completo).
