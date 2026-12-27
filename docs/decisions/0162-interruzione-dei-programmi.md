# 0162 — Interruzione di un programma tradotto che calcola

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** Fase 14B della roadmap; decisioni [0067](0067-programmi-linux.md) e [0072](0072-segnali-dei-programmi-linux.md)

## Contesto

Un programma per Linux riceveva i segnali solo quando chiamava il sistema. Un ciclo infinito in uno script non si fermava con Ctrl+C né si sospendeva con Ctrl+Z.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Il kernel riporta il thread nel traduttore quando arriva un evento scelto da questo** | Il kernel non conosce i segnali, e controlla solo al ritorno da un interrupt |
| Segnali nel kernel | Porta nel kernel regole di un altro sistema |
| Un thread del traduttore che modifica i registri degli altri | Richiede un potere più ampio, e un thread in più per ogni programma |
| Lasciare il limite | Un ciclo infinito si potrebbe solo chiudere, senza eseguire la funzione prevista dal programma |

## Decisione

Due chiamate per il thread corrente, `InterruptProgram` e `GetInterrupted`, descritte in [Processi](../kernel/processi.md#programmi-di-altri-sistemi).

- Valgono solo mentre il thread esegue la memoria a indirizzi scelti, dove sta il programma tradotto: il traduttore non viene mai interrotto a metà.
- Un thread può interrompere solo sé stesso, e solo con eventi che già possiede.
- L'attesa è al massimo un turno del processore, 4 ms.

## Conseguenze

- Funzionano anche `alarm` e `setitimer` in un programma che calcola, e i segnali tra thread, usati dal linguaggio Go.
- Alla ripresa l'indirizzo passa dallo stack del programma, oltre i 128 byte che questo può usare senza spostarlo. `iretq` lo eviterebbe, ma QEMU 8.2 non la accetta da un programma se è attiva la difesa SMAP.

## Verifica

Scenari `servizi`, `chiamate`, `linux-segnali` e `linux-terminale` in QEMU.
