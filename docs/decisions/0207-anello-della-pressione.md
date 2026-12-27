# 0207 — Anello della pressione prolungata

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** [NOVA Interaction Engine](../design/NOVA_INTERACTION_ENGINE.md), cap. 3; decisione [0202](0202-gradi-della-pressione.md), che completa

## Contesto

La pressione prolungata su dock e barra mostrava qualcosa solo dopo il primo grado. Chi ne usa uno solo premeva per tre secondi senza vedere nulla, quindi non poteva scoprirla né sapere quanto mancava. L'anello era previsto fin dall'inizio, ed era già nel prototipo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Accanto al nome delle operazioni, vicino al punto premuto | Attorno al puntatore, come nel prototipo, un dito lo coprirebbe |
| Quando compare | Dopo 250 millesimi di secondo, con `Continua: …` | È il tempo già approvato: un clic normale finisce prima |
| Che cosa misura | Tutta la pressione, fino all'ultimo grado | Un giro solo si legge meglio di uno per grado |
| Con le animazioni ridotte o spente | Avanza solo quando si raggiunge un grado | Resta l'informazione, senza movimento |
| Per chi non lo vede | Niente in più: il testo dice già che cosa succede | L'anello non contiene altro |

## Conseguenze

- Mentre si preme la scrivania ridisegna un riquadro di circa 150 × 40 punti, 25 volte al secondo. Con le animazioni ridotte non lo fa.
- Il toolkit ha un componente `ring`, che le applicazioni potranno usare.

## Verifica

Su Linux: posizione dell'anello a ogni istante, con e senza animazioni, e nessun riquadro durante un clic normale. In QEMU, scenario `gesti`: `mario`, che ha le animazioni ridotte, tiene premuti dock e barra con dito e mouse, e lo schermo coincide con quello atteso a ogni grado. L'anello in movimento cambia a ogni istante, quindi non si confronta con un'immagine: è stato guardato in 32 immagini prese durante una pressione di tre secondi. Resta da provare con un dito vero.
