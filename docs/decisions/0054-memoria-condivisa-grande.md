# 0054 — Memoria condivisa grande

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** il responsabile del progetto, come tappa 12.1 del piano della Fase 12; i dettagli da Claude, con le opzioni consigliate
- **Riferimenti:** specifica, Fase 12; decisioni [0010](0010-handle-e-messaggi.md), [0014](0014-isolamento-dei-dispositivi.md), [0016](0016-memoria-condivisa.md) e [0050](0050-finestre.md)

## Contesto

Un'immagine 4K occupa 32 MiB e una finestra ne usa due, in una sola memoria. Il limite era di 4 MiB, tutti contigui: 64 MiB contigui possono mancare anche con molta memoria libera. Il servizio grafico tiene inoltre aperte le memorie di 64 finestre, oltre i 64 oggetti concessi a un processo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dimensione | Fino a 128 MiB | Due immagini 4K per finestra, con margine |
| Fino a 4 MiB | Un solo blocco contiguo, come prima | I driver esistenti non cambiano |
| Oltre | Blocchi contigui da 2 MiB | Si trovano più facilmente e corrispondono alle pagine grandi del processore |
| Indirizzi per i dispositivi | Uno per blocco, chiesto con `GetMemoryAddress` | Il driver li scopre solo per la memoria che ha collegato |
| Pagine | Da 2 MiB, dove possibile, per processore e unità di isolamento | Meno tabelle e meno tempo con gli interrupt spenti |
| Azzeramento | Senza tenere bloccata la memoria del kernel | Gli altri processori continuano a lavorare |
| Handle, oggetti e aree per processo | Da 64 a 256 | Servono circa 100 oggetti al servizio grafico |

## Conseguenze

- Un driver che usa un solo indirizzo deve rifiutare memoria oltre 4 MiB. Quello dei dischi lo fa.
- Un processo può occupare più memoria del kernel per handle e aree, sempre entro limiti fissi.
- Il costo resta a carico di chi crea la memoria: serve un numero di pagine adeguato nel suo limite.

## Alternative

- **Memoria sempre contigua:** più semplice per i driver, ma le richieste grandi fallirebbero dopo un po' di uso del sistema.
- **Più memorie da 4 MiB per finestra:** nessuna modifica al kernel, ma 16 oggetti per ogni finestra 4K.
- **Pagine sparse da 4 KiB:** 8100 indirizzi da comunicare allo schermo per ogni immagine.

## Verifica

Scenari `condivisa`, `iommu` e `disco`; test di `nova-memory`, `nova-iommu` e `nova-abi`.
