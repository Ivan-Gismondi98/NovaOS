# 0129 — Istruzioni AVX nei programmi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0052](0052-registri-vettoriali.md), [0053](0053-esecuzione-speculativa.md) e [0127](0127-connessioni-cifrate.md)

## Contesto

I programmi potevano usare solo istruzioni vettoriali fino a SSE4.2. Il motore di un browser, i video, le librerie di cifratura e alcuni programmi per Linux hanno parti molto più veloci con AVX e AVX2. Il disegno, da solo, non ne ha bisogno.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Istruzioni | **AVX, AVX2 e quelle che usano gli stessi registri** | Le hanno quasi tutti i computer recenti. L'area da salvare è di 832 byte, uguale per tutti |
| | Anche AVX-512 e AMX | L'area supera 2 KiB o 10 KiB per thread, e pochi programmi le usano |
| Quando salvare | **Sempre tutto, a ogni passaggio tra due programmi** | Come nella decisione 0052: nessun dato altrui resta nei registri |
| Downfall (Intel, dalla sesta all'undicesima generazione) | **AVX vietato se il microcodice non è aggiornato** | Un programma potrebbe leggere dati di altri. Le istruzioni fino a SSE4.2 bastano sempre |
| | AVX sempre permesso, con un avviso | Contro la regola di 0053: nel dubbio la difesa resta attiva |
| Zenbleed (AMD Zen 2) | **Correzione attivata nel processore, sempre** | Costa poco e non richiede di conoscere la versione del microcodice |
| Processori diversi nello stesso computer | **Decide il primo**; se un altro non può seguirlo, l'avvio si ferma | Un programma può spostarsi tra i processori in ogni momento |

## Conseguenze

- La tabella dei registri dei 256 thread possibili passa da 128 a 208 KiB.
- I programmi scelgono da soli: `is_x86_feature_detected!` ora risponde secondo il processore. Quelli di NOVA OS restano compilati per ogni computer a 64 bit.
- I segnali dei programmi Linux conservano anche i registri AVX, nel formato di Linux.
- Un vecchio computer Intel senza aggiornamenti del firmware esegue tutto, ma senza AVX. All'avvio il kernel lo scrive nel registro.

## Verifica

`cargo nova run --scenario isolamento`: valori diversi nei registri AVX di più programmi che processori, e AVX-512 rifiutato. `difese`: con uno Skylake non aggiornato AVX è vietato. `linux-segnali`: registri conservati durante un segnale. `cargo test --package nova-hal`: scelta per i vari processori. QEMU non riproduce i due attacchi: le condizioni vengono dalla documentazione di Intel e dal codice di Linux.
