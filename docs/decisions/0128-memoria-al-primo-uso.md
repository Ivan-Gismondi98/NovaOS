# 0128 — Memoria occupata al primo uso

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 7; decisioni [0020](0020-thread-dei-programmi.md), [0070](0070-librerie-e-memoria-dei-programmi-linux.md) e [0071](0071-copia-dei-processi-linux.md)

## Contesto

Ogni thread occupava subito tutto il proprio stack. Per non sprecare memoria la libreria standard ne dava 256 KiB, contro i 2 MiB degli altri sistemi: poco per programmi con molte funzioni annidate, come il motore di un browser. `fork` copiava invece subito tutta la memoria del programma Linux, anche se spesso il nuovo processo ne usa pochissima.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Stack | **64 KiB subito, il resto al primo uso** | Quasi nessun thread va oltre. Con la dimensione predefinita non cambia nulla |
| | Tutto al primo uso | Ogni thread inizierebbe con alcune interruzioni in più, senza risparmi evidenti |
| Stack più grande della memoria del processo | **Ammesso per i thread, rifiutato all'avvio di un processo** | Un thread di solito ne usa poco. All'avvio è quasi certamente un errore di configurazione |
| Memoria chiesta con `Map` | **Ancora occupata subito** | I servizi ricevono un errore e possono rimediare. Al primo uso verrebbero invece interrotti |
| `fork` | **Pagine in comune fino alla prima modifica** | Il costo non dipende più dalla memoria del programma |
| | Copia immediata | Più semplice, ma lenta con programmi grandi |
| Conteggio delle pagine in comune | **Per intero in ogni processo** | La copia, quando serve, è già nel limite: nessun processo può superarlo separando le pagine |
| | Solo a chi le ha create | Il limite dell'altro crescerebbe all'improvviso, durante una scrittura |

## Conseguenze

- La libreria standard dà ora 2 MiB di stack a ogni thread, come sugli altri sistemi.
- Se le pagine del processo finiscono, uno stack che cresce oltre i 64 KiB lo termina. Prima falliva la creazione del thread.
- Un numero di 16 bit per ogni pagina fisica dice in quanti la usano: 2 MiB ogni 4 GiB di memoria.
- Un programma Linux e la sua copia possono accorgersi dal tempo di una scrittura se una pagina è ancora in comune, come su Linux. Succede solo tra un processo e quelli che ha creato.
- Con il risparmio cresce solo la memoria fisica libera: il limite di ogni processo conta le pagine come prima.

## Verifica

`cargo nova run --scenario thread-programmi`: stack più grandi del processo, pagine azzerate, memoria finita. `servizi`: copie avviate mentre due thread modificano la stessa pagina; senza l'avviso agli altri processori la prova trova modifiche perse, ma non a ogni esecuzione. `linux-shell` e `linux`: `fork` con programmi veri. Prove di `nova-hal` e `nova-memory`.

In QEMU, senza KVM, un `fork` seguito dalla fine del nuovo processo richiede in media:

| Memoria del programma | Copia immediata | Pagine in comune |
|---|---|---|
| Minima | 38 ms | 35 ms |
| Con 8 MB in più | 49 ms | 36 ms |

Il resto del tempo serve ad avviare il processo e il traduttore. Il funzionamento è in [Processi](../kernel/processi.md#memoria).
