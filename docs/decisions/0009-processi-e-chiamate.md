# 0009 — Processi e prime chiamate al kernel

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 6.7, 9 e Milestone 4; DO, cap. 6 (Fase 5)

## Contesto

La specifica chiede processi isolati e invarianti di sicurezza scritti prima del codice. Lascia aperte l'interfaccia delle chiamate e la forma dei permessi. Per provare l'isolamento servono comunque un programma e poche chiamate.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Interfaccia delle chiamate | Provvisoria, sette chiamate, usata solo tramite `nova-rt` | Non anticipa la decisione aperta: si può cambiare senza toccare i programmi |
| Ingresso nel kernel | `int 0x80` | Il processore cambia stack da solo. `syscall` è più veloce, ma lascia al kernel passaggi delicati |
| Memoria del processo letta dal kernel | Pagina per pagina, dopo averne controllato i permessi | Nessun indirizzo del programma viene usato direttamente |
| Formato dei programmi | ELF statico e rilocabile | Lo produce già la toolchain di Rust |
| Posizione in memoria | Casuale per programma, dati e stack | Rende più difficile sfruttare un errore |
| Virgola mobile e istruzioni vettoriali | Disabilitate nei programmi | Finché il kernel non salva quei registri, un programma leggerebbe i dati di un altro. Superata dalla [0052](0052-registri-vettoriali.md) |
| Numero del processore corrente | Limite di un segmento riservato al kernel, invece del registro GS | I programmi possono cambiare GS: così non serve scambiarlo a ogni ingresso |
| Thread per processo | Uno | Basta alle prove; il resto con la Fase 6 |

La descrizione è in [Processi](../kernel/processi.md).

## Alternative

- **`syscall` da subito:** è l'istruzione più veloce. Si potrà adottare dopo aver misurato, cambiando solo `nova-rt` e l'ingresso nel kernel.
- **Tabelle di pagina separate per kernel e programmi:** proteggono i processori esposti a Meltdown, con un costo a ogni chiamata. Rimandate, ma necessarie prima di eseguire programmi non fidati. Aggiunte con la decisione [0053](0053-esecuzione-speculativa.md).
- **Salvare subito i registri vettoriali:** richiede uno spazio diverso per ogni modello di processore. Serve prima delle applicazioni grafiche.

## Conseguenze

- I programmi in virgola mobile usano calcoli software, più lenti.
- I permessi non esistono ancora: un programma può solo usare la propria memoria e scrivere nel registro del kernel.
- La classe di scheduling è scelta da chi avvia il processo, mai dal programma.

## Verifica

Scenari `processo` e `isolamento`, con le controprove descritte nel documento.
