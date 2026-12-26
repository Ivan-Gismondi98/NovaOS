# 0070 — Librerie dinamiche e memoria dei programmi Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisioni [0067](0067-programmi-linux.md), [0068](0068-processi-dei-programmi-linux.md) e [0069](0069-thread-dei-programmi-linux.md)

## Contesto

Quasi tutti i programmi per Linux usano la libreria C `glibc` in modo dinamico. Chiedono inoltre molta più memoria di quanta ne usino: stack da 8 MiB per ogni thread, riserve da 64 MiB per l'allocatore.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Librerie | **Quelle originali, da cartelle concesse al programma** | Compatibilità senza riscrivere nulla. Restano fuori da NOVA OS, che è scritto in Rust |
| | Una libreria C di NOVA OS al loro posto | Enorme, e mai identica |
| Provenienza | **Da decidere con i pacchetti Linux (14B.5)** | Comporta licenze e aggiornamenti. Le prove usano le librerie del computer di sviluppo, senza distribuirle |
| Memoria | **Occupata al primo uso, per la sola area a indirizzi scelti** | Come su Linux. Gli altri programmi conservano la garanzia di oggi: ciò che ottengono è già loro |
| | Occupata subito | Un programma con pochi thread finirebbe la memoria senza usarla |
| Prenotazioni | **Annotate nella tabella delle pagine, senza alcun indirizzo** | Nessun elenco da mantenere. Un indirizzo in una voce assente si potrebbe leggere in anticipo su alcuni processori (L1TF) |
| Richieste eccessive | **Rifiutate solo se superano da sole tutta la memoria del processo** | È la regola predefinita di Linux. Un rifiuto subito è più utile di un'interruzione dopo |

## Conseguenze

- Finita la memoria concessa, un programma Linux termina al primo uso di una nuova pagina, invece di ricevere un errore.
- Ogni processo legge dal disco una propria copia delle librerie. Condividerle richiede memoria di file nel kernel: da valutare con misure.
- Il servizio dei file accetta ora 63 collegamenti invece di 15: ogni programma Linux ne usa uno per cartella.

## Verifica

`cargo nova run --scenario linux-dinamico` e `linux-thread`; per il kernel, `servizi` e le prove di `nova-hal`. Il funzionamento è in [Programmi per Linux](../compat/programmi-linux.md) e [Processi](../kernel/processi.md#programmi-di-altri-sistemi).
