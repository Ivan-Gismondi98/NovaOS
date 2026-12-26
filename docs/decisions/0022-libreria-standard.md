# 0022 — Libreria standard di Rust

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** REV16, cap. 3 e questione S-01; decisioni [0019](0019-servizio-dei-file.md), [0020](0020-thread-dei-programmi.md) e [0021](0021-flussi-programmi-e-data.md)

## Contesto

La REV16 chiede che un programma Rust ordinario funzioni su NOVA OS dalla Fase 8. Rust non conosce il nostro sistema: serve una libreria standard modificata, compilata dai sorgenti.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Modifiche (S-01) | **File nuovi e una piccola correzione**, applicati ai sorgenti della toolchain | Come raccomandato dalla REV16. Si vede con precisione che cosa cambia, e la versione è sempre quella fissata |
| | Copia completa nel repository | 82 MB, difficili da rivedere |
| | Proposta a Rust | Prematura: le interfacce di NOVA cambieranno. È anche un messaggio verso l'esterno |
| Compilatore | **Rust stabile, con le funzioni riservate attivate solo per questa compilazione** | Kernel e strumenti restano sul Rust stabile |
| | Rust nightly | Una seconda toolchain, meno prevedibile |
| Interfaccia | **Quella di Rust, con parti proprie di NOVA** | Permessi ed errori restano quelli del sistema |
| | Libreria C (`relibc`, `musl`) e aspetto di un sistema Unix | Porterebbe percorsi e utenti globali, contrari al modello dei permessi. Serve semmai alla Fase 14B |
| Dati di avvio | **Un canale, un messaggio per dato** | Trasporta anche cartelle e flussi, che sono handle |
| Percorsi non concessi | **`PermissionDenied`** | Un programma distingue ciò che manca da ciò che non può usare |

## Decisione

Come descritto in [Libreria standard](../development/libreria-standard.md).

**Funzioni riservate del compilatore.** `RUSTC_BOOTSTRAP=1` le sblocca nella toolchain stabile. Serve per due motivi: la libreria standard ne fa uso anche su Linux, e il compilatore considera provvisorio ogni sistema che non conosce. La variabile vale solo per questi comandi, eseguiti da `tools/nova-dev`. I programmi si compilano con un elenco vuoto di funzioni ammesse: se ne usano una, la compilazione fallisce.

**Permessi.** La libreria non ne concede: è codice del programma e ha soltanto i canali ricevuti. Un programma scorretto che la aggirasse otterrebbe gli stessi rifiuti dal servizio dei file e dal kernel.

## Conseguenze

- A ogni nuova versione di Rust vanno controllate le modifiche.
- La variabile sblocca anche funzioni che Rust può cambiare senza preavviso. La versione fissata evita sorprese.
- I programmi scritti per Linux si compilano solo se usano la parte comune di `std`.
- Reversibile: i programmi non dipendono da come è realizzata.

## Verifica

`cargo nova run --scenario std`. Controprova: con `/programmi` concessa anche in scrittura la prova fallisce.
