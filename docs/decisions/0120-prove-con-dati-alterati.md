# 0120 — Prove con dati alterati

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** Fase 19 della roadmap

## Contesto

Le prove scritte a mano controllano gli errori a cui si è pensato. Dischi, pacchetti e risposte di rete ostili contengono anche gli altri.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Programma | **Uno strumento nostro, `tools/nova-fuzz`** | Funziona con la toolchain fissata, senza dipendenze, e gli stessi bersagli girano in `cargo nova check` |
| | `cargo-fuzz` con libFuzzer | Più maturo, ma richiede Rust nightly e un motore in C++ |
| | AFL++ | Strumento esterno in C, da installare |
| Guida | **Contatori del codice raggiunto, inseriti dal compilatore** | Senza, le modifiche casuali si fermano quasi sempre ai primi controlli |
| Correzioni nelle librerie altrui | **Patch in `third_party/`** | Come per gli altri difetti. Segnalarli agli autori spetta al responsabile del progetto |

## Decisione

Come descritto in [Prove con dati alterati](../development/prove-con-dati-alterati.md).

## Conseguenze

- I contatori usano opzioni interne di LLVM, che possono cambiare con una nuova versione di Rust. In quel caso si adegua `tools/nova-dev/src/fuzz.rs`; le prove brevi di `cargo nova check` non ne dipendono.
- Il motore è più semplice di libFuzzer e trova meno errori nello stesso tempo. I bersagli sono funzioni che ricevono byte, quindi si potranno usare anche con un altro motore.
- Le prove lunghe si avviano a mano: i controlli automatici del progetto sono in locale.
