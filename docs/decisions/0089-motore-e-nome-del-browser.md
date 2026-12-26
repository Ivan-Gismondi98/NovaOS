# 0089 — Motore e nome del browser

- **Stato:** Approvata
- **Data:** 26 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto
- **Riferimenti:** specifica, cap. 22; REV15, cap. 4 e questione R-01; roadmap, Fase 16

## Contesto

Il cap. 22 chiede di riusare un motore web esistente. La REV15 chiede che ogni programma di NOVA OS sia in Rust, e aveva cambiato il nome del browser in RustyBrowser.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Servo** | In gran parte in Rust e pensato per essere incluso in altri programmi. Il motore JavaScript, SpiderMonkey, è in C++ |
| Chromium | Più compatibile con i siti, ma quasi tutto in C++ e molto più grande |
| Obscura | Nasce per l'automazione, senza finestra, e usa V8, anch'esso in C++. Escluso da Il Señor |

## Decisione

- Il browser si chiama **NOVA Browser**, non RustyBrowser. È l'unica eccezione ai nomi "Rusty…" della REV15.
- Interfaccia e integrazione si scrivono in Rust. Servo mostra le pagine.
- SpiderMonkey è un'eccezione alla regola del solo Rust. Vale soltanto per il motore del browser, che resta isolato dal resto del sistema.

## Conseguenze

- Prima di adottarlo si prova Servo su siti reali, come chiede il cap. 22, e si presentano i risultati al responsabile del progetto.
- Servo e SpiderMonkey vanno portati su NOVA OS: serve un compilatore C++ per il sistema, che oggi manca.
- La specifica si aggiornerà con la prossima revisione. Quelle esistenti non cambiano.

## Verifica

Nessuna: non c'è ancora codice.
