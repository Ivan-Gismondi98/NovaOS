# 0166 — Più unità di isolamento e aree riservate dal firmware

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 11.5; decisioni [0014](0014-isolamento-dei-dispositivi.md) e [0165](0165-isolamento-amd.md)

## Contesto

Molti computer hanno più di un'unità: nei portatili Intel, di solito, una per la grafica integrata e una per il resto. Il firmware può inoltre chiedere che alcuni dispositivi raggiungano sempre certe aree: la grafica integrata vi legge l'immagine mostrata all'avvio. Finora in entrambi i casi l'isolamento restava spento.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Unità | **Tutte o nessuna** | Se una non è adatta, i suoi dispositivi sarebbero liberi e la protezione solo apparente |
| | Solo quelle adatte | Più dispositivi protetti, ma nessuna garanzia per il kernel |
| Aree riservate | **Solo alla scheda grafica, finché non la usa un driver** | È l'unica che il kernel non ferma all'avvio. Agli altri servivano solo durante l'avvio, per esempio per la tastiera USB |
| | A tutti i dispositivi che il firmware indica | Lascia accessi che nessuno usa |
| Area che si trova nella memoria del sistema | **Rifiutata e segnalata** | Un firmware difettoso non deve poter esporre il kernel. Al più si perde l'immagine iniziale |
| | Tolta dalla memoria del sistema | Va fatto prima di conoscere i dispositivi, e un errore del firmware può costare molta memoria |

## Decisione

Come descritto in [Dispositivi](../kernel/dispositivi.md#isolamento-della-memoria).

## Conseguenze

- L'isolamento può attivarsi anche sui portatili Intel. Va confermato su un computer reale.
- Resta spento se un dispositivo AMD si presenta con il numero di un altro.

## Verifica

Test di `nova-acpi` con tabelle come quelle di un portatile. Lo scenario `iommu-riservata` controlla un'area concessa e una rifiutata, ma non che la scheda grafica usi la prima. QEMU offre una sola unità: con più di una è provata soltanto la scelta di quella giusta, su Linux.
