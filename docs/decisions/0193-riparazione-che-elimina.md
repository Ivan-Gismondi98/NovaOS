# 0193 — Riparazione che elimina le parti irrecuperabili

- **Stato:** Approvata, realizzata in parte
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

## Realizzazione

Il responsabile del progetto ha approvato il piano il 27 dicembre 2026, con **una conferma per ogni file o cartella**. Le tappe sono quattro:

1. elenco di ciò che si perderebbe, realizzato in `nova-ext4-check`;
2. recupero su un altro disco, realizzato in `nova-ext4-check`;
3. eliminazione con conferma, realizzata in `nova-ext4-check`;
4. finestra per l'utente. Il servizio che la finestra userà è realizzato: decisione [0196](0196-servizio-di-riparazione.md).

Il recupero su un altro disco non è obbligatorio, ma se manca un disco l'utente lo sa prima di ogni conferma.

## Conseguenze

- La riparazione da sola si comporta ancora come nella 0169: non elimina nulla. L'eliminazione è un'operazione a parte, che accetta una sola perdita confermata.
- Finché manca la finestra, l'utente non può ancora usarla: la usano solo le prove.
- Il recupero lascia un rapporto accanto ai file copiati, e non modifica il disco danneggiato.
- Il percorso di un file si mostra solo se le cartelle superiori si leggono ancora.
