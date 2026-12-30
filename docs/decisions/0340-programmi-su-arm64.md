# 0340 — Programmi isolati e difese dall'esecuzione speculativa su ARM64

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; [processi](0009-processi-e-chiamate.md), [esecuzione speculativa](0053-esecuzione-speculativa.md), [decisione 0297](0297-memoria-e-processori-su-arm64.md)

## Contesto

Su ARM64 il kernel arrivava al primo thread, ma non poteva avviare programmi. Servono il passaggio tra programma e kernel, le chiamate, lo stato dei registri vettoriali e le difese che x86-64 ha già. Lo stato della Fase 18 resta «non iniziata»: cambiarlo spetta al responsabile del progetto.

## Alternative

| Tema | Scelta | Altre possibilità |
|---|---|---|
| Chiamata di NOVA OS | **`svc #0x80`**, numero in `x8`, argomenti da `x0` a `x2`, risultato in `x0` | `svc #0`, che è la chiamata di Linux: distinguerle permetterà di eseguire i suoi programmi |
| Tabelle separate | **Cambio di `TTBR1` a ogni ingresso, con un identificativo per il kernel e uno per i programmi** | Un'unica tabella: più veloce, ma esposta a Meltdown sui processori che lo sono |
| Scelta delle difese | **Dichiarazioni del processore, poi gli elenchi usati da Linux; chi non compare si considera esposto** | Attivare tutto ovunque: inutile e costoso sui processori recenti |
| Previsioni e cronologia | **Istruzione, sequenza di salti o firmware**, secondo il processore | Solo firmware: quelli vecchi non hanno la procedura |
| Prove | **Lo stesso programma di prova**, con una parte per architettura | Un programma per ARM64 a parte: proverebbe altro |

## Decisione

- Le scelte in grassetto. Tutti gli altri registri si conservano durante una chiamata.
- **Le pagine del kernel non sono mai globali**, così nessuna traduzione resta valida nei programmi.
- I programmi non possono usare contatori di prestazioni, comandi sulle cache, canale di debug, attesa di un interrupt e registri di sistema.
- Prima di eseguire una pagina appena scritta, il kernel allinea la cache delle istruzioni: su ARM64 non avviene da sé.
- **Una difesa che manca si scrive in maiuscolo all'avvio**, come su x86-64. Il kernel prosegue.
- I programmi restano file ELF caricabili a qualsiasi indirizzo. Il kernel accetta solo quelli della propria architettura.

## Conseguenze

Il gestore dei servizi funziona senza modifiche al suo comportamento. Gli altri programmi del sistema aspettano i driver.

I programmi per Linux restano esclusi: `svc #0` termina il programma. È una voce nuova della Fase 18.

La prova `arm64-thread` a volte falliva, anche prima di questa modifica: misurava la memoria libera prima che il kernel avesse finito di recuperarla. Ora attende fino a 5 secondi, con la stessa soglia: le pagine perse davvero non tornano e la prova fallirebbe comunque.

## Verifica

Nove scenari in QEMU, elencati in [Kernel su ARM64](../kernel/arm64.md#programmi). La scelta delle difese per i principali processori si prova anche su Linux. **QEMU non esegue nulla in anticipo e non simula la cache delle istruzioni:** le prove mostrano che i passaggi funzionano, non che fermino un attacco.
