# 0163 — Schermo del terminale

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisione [0161](0161-terminale.md)

## Contesto

I programmi a tutto schermo scrivono testo mescolato a sequenze per colori e posizione. Per mostrarlo serve un interprete, che riceve dati non affidabili.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Interprete | **Libreria propria, senza `unsafe` e senza sistema operativo** | Piccola, si prova ovunque, ammette solo ciò che serve |
| | `alacritty_terminal` | Matura, ma richiede thread, processi e terminali del sistema ospite |
| | `vt100` | Richiede la libreria standard, e copre meno sequenze |
| Modello | **`xterm`, con il nome `xterm-256color`** | È quello che i programmi conoscono meglio |
| Larghezza dei caratteri | **`unicode-width` 0.2** | Tabelle aggiornate dal progetto `unicode-rs`, senza dipendenze |
| Lettura di titolo e appunti | **Mai** | Un file mostrato con `cat` potrebbe far scrivere comandi |

## Conseguenze

- La finestra di RustyTerminal deve solo disegnare celle e inviare tasti.
- Le sequenze non riconosciute si ignorano.

## Verifica

Prove di `nova-terminal-screen` e confronto descritto in [Terminale](../compat/terminale.md#prove).
