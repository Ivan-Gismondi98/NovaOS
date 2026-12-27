# 0160 — Avvio del sistema da una chiavetta

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** Fase 15 della roadmap; decisioni [0078](0078-piano-di-installazione.md), [0111](0111-dischi-usb.md) e [0117](0117-installazione-da-usb.md)

## Contesto

La Fase 15 prevede una chiavetta con un sistema Live. Il sistema cercava il proprio disco solo tra quelli interni.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Contenuto | **Le stesse partizioni di un'installazione** | Aggiornamenti, ritorno alla versione precedente e riparazione funzionano senza altro codice |
| | Un'immagine in sola lettura con i dati in memoria | Non lascia tracce, ma perde tutto allo spegnimento e occupa la memoria. Si può aggiungere come modalità |
| Ricerca | **Prima i dischi interni, poi quelli USB per 20 secondi** | Un computer con il sistema su un disco interno non attende e non esamina le chiavette |
| | Tutti insieme | Una chiavetta con una copia delle partizioni potrebbe prendere il posto del disco interno |
| Chiavetta tolta | **Il sistema la cerca finché non torna** | Un contatto difettoso non obbliga a riavviare il computer |
| | Spegnimento dopo pochi tentativi | Perde la possibilità di riprendere |
| Dischi interni | **Mai modificati né mostrati** | Chi prova il sistema non deve temere per i propri dati |

## Decisione

Come descritto in [Avvio da una chiavetta](../boot/avvio-da-chiavetta.md).

## Conseguenze

- Le decisioni della roadmap proseguono dal numero 0160: gli intervalli precedenti sono occupati.
- Il comando che crea la chiavetta verrà dopo quello che prepara il disco della scrivania, di cui può riusare il contenuto.
- Scrivere una chiavetta vera e usarla su un computer vero richiede un'autorizzazione esplicita.

## Verifica

Scenario `sistema-usb` in QEMU.
