# 0180 — Topologia dei processori

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 7; DO, cap. 8; decisioni [0007](0007-piu-processori.md) e [0008](0008-thread-e-scheduler.md)

## Contesto

Per lo scheduler tutti i processori erano uguali. Nei computer attuali non è così: due processori possono dividersi lo stesso core, i core possono essere veloci oppure a basso consumo, e gruppi di core possono avere cache e memoria proprie. Due lavori pesanti finivano sullo stesso core anche con altri liberi.

Lo scheduler definitivo, con profili ed energia, resta una decisione aperta. Qui si stabilisce solo come usare le informazioni sulla disposizione dei processori.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Core, cache e tipo | **Letti dal processore** | Ogni processore conosce la propria posizione, senza interpretare codice del firmware |
| | Tabella ACPI PPTT | Sui computer x86 di solito manca |
| Nodi | **Tabella ACPI SRAT** | È l'unica fonte |
| Prima scelta | **Un core del tutto libero** | Due thread sullo stesso core se ne dividono la velocità |
| Seconda scelta | **Core veloce per le classi Critical, Realtime e Interactive, efficiente per Background e Idle** | Chi usa il computer non aspetta, il lavoro di fondo consuma meno |
| Terza scelta | **L'ultimo processore usato, poi lo stesso nodo, poi la stessa cache** | I dati del thread possono essere ancora vicini |
| Posto migliore che si libera | **Il thread ci passa alla fine del proprio turno** | Al massimo 4 ms, senza interrompere nessuno |

## Decisione

Come descritto in [Processori](../kernel/processori.md#topologia).

## Conseguenze

- Le preferenze valgono solo tra processori liberi: nessuno resta fermo se un thread può usarlo.
- Con il computer scarico, il lavoro di fondo usa i core efficienti e dura di più.
- Il tempo su un core lento vale quanto quello su uno veloce, quando si divide tra i thread.
- La memoria segue il nodo con la [decisione 0186](0186-memoria-vicina.md).

## Verifica

Prove su Linux con le risposte di processori Intel e AMD, ibridi e non, e con 500 disposizioni casuali. Scenario `topologia` in QEMU, con due CPU. QEMU non simula core di tipo diverso: quella parte non è mai stata provata in un sistema avviato.
