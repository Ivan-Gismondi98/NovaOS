# 0374 — Programmi fino a 10 MiB

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** [processi](../kernel/processi.md), [messaggi](../kernel/messaggi.md); decisione [0372](0372-permessi-per-sito.md)

## Contesto

Il kernel rifiutava i programmi oltre 8 MiB, perché di ognuno conserva una copia nel proprio heap. La finestra di NOVA Browser, con le password di RustyVault, i certificati revocati e i permessi per sito, è arrivata a 8,02 MiB: in QEMU non si avviava più, e nessun controllo precedente se n'era accorto.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Limite per un programma | 10 MiB invece di 8 | La finestra del browser ne occupa l'80% |
| Limite per tutti insieme | Resta 32 MiB | È questo che protegge lo heap del kernel, di 64 MiB |
| Dove è scritto | Una volta sola, in `nova-abi` | Prima lo ripetevano il kernel e `nova-system` |
| Avviso | `cargo nova` avvisa dal 90%, e si ferma oltre il limite | Si vede compilando, senza attendere QEMU |

## Alternative scartate

- **Compilare la finestra per occupare meno:** nessun cambiamento nel kernel, ma probabilmente disegnerebbe più lentamente. Resta possibile se il programma crescerà ancora.
- **Un limite molto più alto:** pochi programmi basterebbero a occupare i 32 MiB comuni.

## Conseguenze

- Un programma da 10 MiB occupa quasi un terzo della memoria comune, invece di un quarto: tre così grandi conservati insieme non lasciano posto a un quarto.
- Nessun controllo sul contenuto dei programmi cambia.

## Verifica

Prova dell'avviso in `nova-dev`; in QEMU, scenari `browser-siti` e `browser`.
