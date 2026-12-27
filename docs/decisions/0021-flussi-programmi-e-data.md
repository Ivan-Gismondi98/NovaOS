# 0021 — Flussi di byte, programmi da un file e data

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 6 e 9; REV16, cap. 3; decisioni [0010](0010-handle-e-messaggi.md) e [0011](0011-avvio-e-servizi.md)

## Contesto

La libreria standard di Rust si aspetta tre cose che il kernel non offriva: ingresso e uscita che più programmi possono condividere, l'avvio di un programma partendo dal suo file e la data.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Ingresso e uscita | **Un oggetto dedicato, che trasporta solo byte** | I suoi capi si duplicano senza problemi: un programma può passare la propria uscita a quelli che avvia |
| | Canali duplicabili | Un canale può contenere altri canali; con più copie dello stesso capo il kernel non potrebbe più escludere code che contengono sé stesse, cioè memoria persa |
| | Memoria condivisa tra i programmi | Un programma scorretto potrebbe alterare ciò che un altro ha già scritto |
| Programmi | **Il kernel riceve il contenuto e ne conserva una copia** | Nessuno può cambiarlo dopo il controllo; il kernel non conosce file e cartelle |
| | Il kernel legge il file | Porterebbe il filesystem nel kernel |
| | Solo programmi caricati all'avvio | Impedirebbe di usare quelli su disco |
| Data | **Quella che Limine legge all'avvio**, più il tempo trascorso | Nessun driver; basta per file e registri |
| | Driver dell'orologio della macchina | Servirà per regolare la data e dopo una sospensione |

## Decisione

Come descritto in [Handle e messaggi](../kernel/messaggi.md#flussi-di-byte), [Processi](../kernel/processi.md#programmi) e [Protocollo di avvio](../boot/protocollo-di-avvio.md).

Creare un programma non dà alcun privilegio: il processo avviato riceve soltanto pagine e handle di chi lo avvia. Chi può leggere un file può quindi eseguirlo; una regola che limiti i programmi eseguibili, per esempio a quelli firmati, resta da definire con pacchetti e sandbox.

## Conseguenze

- Il kernel esamina file scelti dai programmi. Il lettore ELF non usa `unsafe`, controlla ogni valore ed era già provato con file alterati.
- Contenuti di flussi e programmi occupano memoria del kernel: contano tra le pagine di chi li crea e hanno un limite comune di 16 MiB, 24 dal 27 dicembre 2026: i programmi del sistema completo, con la voce, ne occupano già 12.
- Il protocollo di avvio passa alla versione 2.

## Verifica

`cargo nova run --scenario messaggi`, `servizi` e `dati`.
