# 0165 — Isolamento dei dispositivi sui computer AMD

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 11.5; decisione [0014](0014-isolamento-dei-dispositivi.md)

## Contesto

Sui computer Intel ogni dispositivo raggiunge solo la memoria del proprio driver. Su quelli AMD la protezione mancava: serve un'altra unità, AMD-Vi, con regole uguali e formati diversi.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Codice | **Una parte comune e una per produttore** | Le regole di sicurezza stanno in un solo punto |
| | Un modulo separato per AMD | Due copie delle stesse regole, che col tempo si allontanano |
| Dispositivi non previsti | **Una voce che vieta tutto, per ognuno dei 65.536 possibili** | Per AMD-Vi una voce vuota consente ogni accesso. La tabella occupa 2 MiB |
| | Solo quelli trovati all'avvio | Uno sfuggito alla ricerca resterebbe libero |
| Interrupt | **Una tabella per dispositivo** | Un dispositivo non può generare quelli di un altro |
| Prime unità, che non sanno scartare tutte le copie insieme | **Isolamento non attivato** | Potrebbero conservare ciò che ha impostato il firmware |
| Più unità, aree riservate, dispositivi che si presentano con il numero di un altro | **Isolamento non attivato**, come per Intel | Un'attivazione parziale darebbe una falsa sicurezza |

## Decisione

Come descritto in [Dispositivi](../kernel/dispositivi.md#isolamento-della-memoria).

## Conseguenze

- `kernel/nova-vtd` diventa `kernel/nova-iommu`.
- L'unità AMD simulata da QEMU 8.2 non distingue i dispositivi oltre un collegamento tra bus, e quasi sempre non registra gli accessi rifiutati. La prova usa quindi un dispositivo collegato direttamente, e la lettura degli accessi rifiutati è provata solo su Linux.
- Nessun computer AMD è stato ancora provato.

## Verifica

Test di `nova-iommu` e `nova-acpi`, scenari `iommu` e `iommu-amd`. Con l'unità AMD sono stati provati a mano anche `sistema`, `volumi`, `installazione-nvme` e `disco-sata`, con i dischi collegati direttamente.
