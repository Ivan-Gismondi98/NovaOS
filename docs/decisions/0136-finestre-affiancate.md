# 0136 — Finestre affiancate

- **Stato:** Piano approvato; dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0050](0050-finestre.md), [0075](0075-input-delle-finestre.md) e [0102](0102-barra-dock-e-ripartenza.md)

## Contesto

La tappa 13.9 prevede l'affiancamento. Finora una finestra poteva solo occupare tutto lo spazio libero o un posto scelto a mano.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove si affianca | Metà sinistra o metà destra dello spazio lasciato da barra e dock | Il caso più comune: due documenti insieme |
| Tastiera | Sistema+Sinistra e Sistema+Destra. Ripetere lo stesso tasto riporta la finestra com'era | Come Sistema+Su per ingrandirla |
| Mouse e tocco | Trascinare la barra del titolo fino al bordo sinistro o destro. In alto la finestra si ingrandisce | Nessun comando da imparare |
| Prima di lasciarla | Un riquadro del colore principale mostra il posto che prenderà. Allontanandosi dal bordo sparisce | Un gesto facile da fare per caso si deve vedere prima e poter annullare |
| Quanto vicino al bordo | 2 punti con il mouse, 12 con un dito | Il dito copre il bordo e non è preciso |
| Tornare com'era | Con gli stessi tasti, o trascinandola via | La dimensione precedente non si perde |
| Una finestra che non sta nella metà | Mantiene la larghezza minima e copre parte dell'altra | L'applicazione resta usabile |
| Ridimensionarla | Si può, e da quel momento non è più affiancata | È una scelta esplicita di chi la usa |
| Chi decide | Il gestore delle finestre, nel servizio grafico | Funziona anche mentre la scrivania riparte |

Il riquadro non compare nelle catture dello schermo, come il puntatore.

## Alternative scartate

- **Quarti di schermo e griglie.** Utili sugli schermi grandi, ma servono altri tasti e altre zone. Si possono aggiungere senza cambiare ciò che esiste.
- **Proporre subito un'altra finestra per la metà libera.** Interrompe chi voleva affiancarne una sola.
- **Ridimensionare insieme le due finestre vicine.** Richiede di ricordare le coppie; rimandato.

## Conseguenze

- Una finestra non si può più lasciare con il puntatore esattamente sul bordo dello schermo senza affiancarla. A 3 punti di distanza resta dove si vuole.
- I profili di gesti e le Impostazioni conoscono le due nuove operazioni, `affianca-a-sinistra` e `affianca-a-destra`.
