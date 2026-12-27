# 0193 — Riparazione che elimina le parti irrecuperabili

- **Stato:** Approvata, non ancora realizzata
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto
- **Riferimenti:** decisione [0169](0169-controllo-ext4.md); [Controllo e riparazione di ext4](../storage/controllo-ext4.md)

## Contesto

La riparazione di ext4 corregge solo ciò che non elimina nulla. Se un file è irrecuperabile non scrive niente, e il filesystem resta danneggiato. La decisione 0169 lasciava aperta la scelta di offrire anche una riparazione che elimina.

## Decisione

NOVA OS può eliminare blocchi o parti irrecuperabili, a queste condizioni:

1. Prima tenta il recupero, quando è possibile.
2. Mostra con chiarezza quali dati andranno persi.
3. Chiede una conferma esplicita per ogni operazione. Una conferma non vale per quelle successive.
4. Non elimina mai nulla da solo.
5. Se possibile, conserva un rapporto dell'operazione.

## Conseguenze

- Fino alla realizzazione vale il comportamento della 0169: non si elimina nulla.
- I file danneggiati oggi si indicano con il numero. Per mostrare i dati coinvolti servirà il percorso, quando si può ricavare.
- La realizzazione richiede un piano approvato dal responsabile del progetto.
