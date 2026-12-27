# 0203 — Ordine delle parti della scrivania

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, REV17, cap. 5; decisione [0174](0174-parti-nascoste-della-scrivania.md), che completa

## Contesto

In Edit Mode si nascondevano parti di barra, launcher e Controlli rapidi, senza poterne cambiare l'ordine. La REV17 lo prevede.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si sposta | Le voci a destra nella barra, i due gruppi del launcher, le righe dei Controlli rapidi | A sinistra nella barra ci sono i menu che il puntatore cerca nell'angolo |
| Come | Due frecce accanto a ogni voce, un posto alla volta | Funzionano allo stesso modo con mouse, tocco, tastiera e lettore dello schermo |
| Tra una parte e l'altra | Una voce non passa dalla barra ai Controlli rapidi | Hanno forme diverse: servirebbero componenti nuovi |
| "Ripristina" | Riporta visibilità e ordine della parte scelta | È una sola azione da annullare |
| Dove si salva | Con le parti nascoste, una lettera per voce | Con i nomi interi il testo più lungo supererebbe il limite di un messaggio, 1000 byte |

## Alternative

- **Trascinare le voci nella barra.** Un trascinamento breve si confonde con un clic sui menu. Si può aggiungere come nel dock.
- **Barra in basso.** Era da progettare: si è aggiunta con la decisione [0208](0208-posizione-della-barra.md).

## Conseguenze

- Una voce sconosciuta nel file si tralascia, e una che manca va in fondo: una versione nuova può aggiungerne.
- In Edit Mode l'interruttore e le frecce di una voce stanno sulla stessa riga. Anche con il testo al 150% il pannello entra in uno schermo da 1280×800.

## Verifica

Su Linux: spostamento, limiti, annullamento, "Ripristina", uscita senza salvare, file con voci ripetute o sconosciute, altezza del pannello. In QEMU, scenario `disposizione`: `mario` sposta il proprio nome nella barra e Non disturbare nei Controlli rapidi, e sul disco resta l'ordine confermato.
