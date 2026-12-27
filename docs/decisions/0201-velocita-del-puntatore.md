# 0201 — Velocità del puntatore

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV17, cap. 3; decisione [0075](0075-input-delle-finestre.md)

## Contesto

Il puntatore percorreva sempre un punto per ogni passo del mouse. Con un mouse molto sensibile, o su uno schermo in 4K, può essere troppo o troppo poco.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Valori | Dal 25% al 300%, a passi di 25. Inizialmente 100% | Più in basso il puntatore sembrerebbe fermo, e riportarlo indietro con il mouse sarebbe difficile |
| Accelerazione | Nessuna, come prima | Lo stesso movimento della mano dà sempre lo stesso spostamento |
| Dispositivi | Solo quelli che indicano un movimento. Tavolette e tocco indicano un punto dello schermo | Per loro una velocità non avrebbe senso |
| Per chi | Per ogni utente, su tutti i mouse | Una per mouse richiede di riconoscerli, e può venire dopo |
| Profili salvati | Non la contengono | Dipende dal mouse, non dal modo di lavorare |

## Conseguenze

- A bassa velocità le frazioni di punto si sommano: nessun movimento va perso.
- La velocità della rotellina non cambia.

## Verifica

Su Linux: frazioni, valori ammessi, file e pagina delle Impostazioni. In QEMU, scenario `gesti`: `mario` sceglie il 50%, e da lì il mouse simulato percorre il doppio. Se la scelta non valesse, i clic successivi cadrebbero altrove e le immagini sarebbero diverse.
