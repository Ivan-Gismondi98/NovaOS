# 0210 — Memoria delle applicazioni occupata solo quando serve

- **Stato:** Proposta dall'autore, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV19, cap. 4-7; decisioni [0009](0009-processi-e-chiamate.md), [0076](0076-riservatezza-e-guasti-delle-finestre.md), [0128](0128-memoria-al-primo-uso.md), [0154](0154-rustymonitor.md) e [0176](0176-rustyshot.md)

## Contesto

Con alcune applicazioni aperte RustyShot si interrompeva, o non si avviava. La prova è stata ripetuta in QEMU con 1 GB di memoria: con RustyFiles, Impostazioni e RustyMonitor aperti, Stamp mostrava "Questa applicazione non si è avviata" mentre il computer usava il 13% della memoria. Dopo la correzione se ne aprono undici.

Ogni applicazione con finestre riservava 128 MiB per tutta la sua durata, usandone di solito circa 16. Quando non bastavano, la richiesta si dimezzava fino a trovare posto: l'applicazione partiva con troppo poca memoria e si fermava al primo lavoro impegnativo. RustyShot ne chiedeva in più 13 MiB per preparare l'anteprima.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Memoria di un'applicazione | 128 MiB restano il limite, ma non si sottraggono in anticipo. Lo stesso vale per i 64 MiB dei programmi per Linux | Si possono tenere aperte molte applicazioni. Nessuna può comunque superare il proprio limite |
| Come | L'opzione `SHARE_PAGES` del kernel, che i programmi per Linux usano già, con `share_memory` nella libreria standard | Nessun meccanismo nuovo |
| Chi avvia | Un sedicesimo del suo limite, al massimo 4 MiB, resta soltanto a lui | La sessione deve poter chiudere le applicazioni anche quando hanno finito la memoria |
| Memoria quasi piena | Con meno di 32 MiB liberi una nuova applicazione non parte, e la scrivania dice di chiuderne una | Un avviso chiaro invece di un'interruzione |
| Come si sa quanta ne resta | `GetUsage` con zero al posto dell'handle risponde per il processo che chiama | Un programma vede soltanto i propri dati: non serve un diritto in più |
| Scrivania | Continua a riservare la propria | Deve funzionare qualunque cosa facciano le applicazioni |
| Anteprima di RustyShot | Si calcola una riga alla volta | Al posto di 13 MiB bastano 20 KiB, con lo stesso risultato |

## Alternative

- **Ridurre i 128 MiB.** Un'applicazione a tutto schermo in 4K ne ha bisogno davvero.
- **Correggere soltanto RustyShot.** Le altre applicazioni avrebbero continuato a partire con poca memoria.
- **Chiudere da sé un'applicazione quando la memoria finisce.** Può far perdere il lavoro. Appartiene alla gestione progressiva della memoria della REV19, ancora da fare.

## Conseguenze

- Un'applicazione non ha più la certezza di trovare tutti i suoi 128 MiB. Se la memoria finisce mentre lavora, quella che ne chiede altra può interrompersi; le altre continuano.
- Il kernel tiene per sé un quarto della memoria, e i servizi riservano la propria: con 1 GB alla sessione ne restano circa 340 MiB, 128 dei quali della scrivania. Con `cargo nova desktop` la macchina ne ha ora 2.
- Il servizio grafico, il blocco dello schermo e gli altri servizi hanno memoria propria, che le applicazioni non possono usare.

## Verifica

Su Linux: conti della memoria condivisa e margine, risposta del gestore, anteprima identica alla precedente. In QEMU: scenario `schermata` con sei finestre di RustyShot aperte insieme, `processo` e `servizi` per la domanda sulla propria memoria, applicazioni per Linux.
