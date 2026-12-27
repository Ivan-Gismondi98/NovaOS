# 0169 — Controllo e riparazione di ext4

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, roadmap, Fasi 8 e 15; decisioni [0018](0018-filesystem.md) e [0081](0081-riparazione.md)

## Contesto

Un filesystem dei dati danneggiato si poteva riparare solo con `e2fsck`, da Linux. Anche un danno piccolo, come una mappa dello spazio libero rovinata, impediva di aprire tutti i file. La decisione 0081 prevedeva di segnalare soltanto, perché una riparazione automatica può peggiorare la situazione.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Strumento | **Libreria propria in Rust** | `rsext4` non ne ha una. La regola del progetto è di usare solo Rust |
| | `e2fsck` con la compatibilità Linux | È scritto in C, e nell'ambiente di recupero la compatibilità non c'è |
| Danni ambigui | **Si segnalano, e non si scrive nulla** | Un blocco creduto libero per errore verrebbe coperto da un nuovo file |
| | Eliminare la parte danneggiata, come `e2fsck` | Serve una scelta consapevole dell'utente, caso per caso |
| Strutture con la somma sbagliata ma coerenti | **Si conservano e si ricalcola la somma** | Rifiutarle renderebbe irraggiungibili file quasi sempre intatti. `e2fsck` fa lo stesso |
| Interruzioni | **Si ripete da capo** | Ogni correzione si ricava da ciò che resta sul disco: un registro proprio non serve |

## Decisione

Come descritto in [Controllo e riparazione di ext4](../storage/controllo-ext4.md). Sostituisce la parte della decisione 0081 sui dati danneggiati: si riparano, ma solo su richiesta e senza eliminare nulla.

## Conseguenze

- Il programma di riparazione per l'utente dovrà mostrare i danni e chiedere conferma prima di scrivere.
- La riparazione che elimina le parti irrecuperabili è decisa nella [0193](0193-riparazione-che-elimina.md), e non è ancora realizzata.

## Verifica

Prove di `storage/nova-ext4-check` e `boot/nova-recovery`; `cargo nova fuzz ext4-riparazione`; `cargo nova run --scenario recupero`.
