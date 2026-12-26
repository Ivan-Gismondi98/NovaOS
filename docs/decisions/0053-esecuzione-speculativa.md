# 0053 — Difese dall'esecuzione speculativa

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 6 e 7; decisione [0009](0009-processi-e-chiamate.md)

## Contesto

La memoria del kernel restava mappata, anche se vietata, mentre giravano i programmi. Su un processore esposto a Meltdown un programma l'avrebbe potuta leggere; con Spectre avrebbe potuto influenzare il kernel o altri programmi. Era il principale limite noto prima di eseguire programmi non fidati.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Quando attivare le difese | **Secondo ciò che il processore dichiara; nel dubbio attive** | Nessun costo inutile sui processori recenti |
| | Sempre tutte | Più semplice, ma rallenta anche chi non ne ha bisogno |
| | Con un'opzione di avvio per spegnerle | Un modo in più per indebolire il sistema; si aggiungerà solo se servirà |
| Meltdown | **Il kernel usa solo le proprie tabelle; quelle di un processo servono solo al programma** | Il kernel non usa mai gli indirizzi dei programmi: bastano le tabelle già presenti, senza memoria in più |
| | Due tabelle per ogni processo, come Linux | Serve a chi legge la memoria del programma dai suoi indirizzi |
| Spectre 2 nel kernel | **Comandi del processore (IBRS)** | Funzionano con Rust stabile |
| | Salti sostituiti dal compilatore (retpoline) | Richiede Rust nightly |
| Spectre 2 tra programmi | **IBPB a ogni cambio di processo** | Nessuna eccezione da ricordare |
| | Solo per i programmi che lo chiedono, come Linux | Più veloce; da valutare con misure su processori reali |
| Retbleed e SRSO su AMD | **IBPB a ogni ingresso** | L'unica difesa possibile senza modificare il compilatore |
| | Ritorni sostituiti dal compilatore | Molto più veloce, ma richiede Rust nightly |
| Spectre 1 | **Limiti senza salti e attese nei punti che ricevono valori dai programmi** | Protegge i punti di ingresso con poco codice |
| Traduzioni memorizzate (PCID) | **Non ancora usate** | Riducono il costo solo sui processori esposti a Meltdown, ma complicano la rimozione delle pagine |

## Decisione

Come descritto in [Difese dall'esecuzione speculativa](../kernel/esecuzione-speculativa.md), con i limiti elencati lì.

## Conseguenze

- Chiamate e messaggi costano di più, in misura diversa per ogni processore: su un Intel recente circa 76 ns per chiamata, su uno esposto circa 1,2 µs ([misure](../kernel/esecuzione-speculativa.md#costo-misurato)). Il costo maggiore è atteso, ma non misurato, sui processori AMD fino a Zen 4, dove ogni ingresso scarta le previsioni.
- Il codice di ingresso è più lungo e ha regole proprie su ciò che può usare.
- I registri vettoriali vanno sostituiti subito a ogni cambio di programma, come prevede la decisione [0052](0052-registri-vettoriali.md).
- Le scelte non cambiano l'interfaccia dei programmi e si possono modificare una per una.

## Verifica

Prove di `kernel/nova-hal`, `kernel/nova-speculation` e `kernel/nova-capability`; `cargo nova run --scenario difese`, `--scenario difese-amd` e `--scenario costo`. Le prove, in emulazione e con KVM su un Intel Core i7-13700H, dimostrano che le difese sono applicate, non che fermino un attacco.
