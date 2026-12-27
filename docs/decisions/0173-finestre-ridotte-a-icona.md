# 0173 — Finestre ridotte a icona

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, Fase 13; decisioni [0075](0075-input-delle-finestre.md), [0132](0132-desktop-virtuali.md) e [0133](0133-panoramica.md)

## Contesto

I profili di gesti prevedevano già Sistema+Giù per ridurre a icona una finestra, senza effetto. La barra del titolo aveva solo i pulsanti per ingrandire e chiudere.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Come si riduce | Con un terzo pulsante nella barra del titolo o con Sistema+Giù, che si può cambiare | Mouse, tocco e sola tastiera |
| Che cosa resta | Il programma continua a lavorare, e nel dock resta il segno dell'applicazione aperta | Ridurre non è chiudere |
| Dove va la tastiera | Alla finestra usata prima, se ce n'è una visibile | Come quando se ne chiude una |
| Come torna | Dal dock, dal menu Finestre o dalla panoramica, dov'era e con la stessa misura | Sono i posti in cui si cercano già le finestre |
| Alt+Tab | Passa tra le finestre visibili. Se non se ne vede nessuna, richiama l'ultima ridotta | Chi usa solo la tastiera non resta senza finestre |
| Panoramica | La mostra con la scritta «ridotta a icona» | Si distingue da quelle visibili |
| Più desktop | Resta nel suo desktop, che non si chiude finché la contiene | La si ritrova dove la si era lasciata |

## Alternative

- **Una fila di icone sulla scrivania o nel dock.** Occuperebbe spazio per ripetere ciò che dock e panoramica mostrano già.
- **Alt+Tab anche tra quelle ridotte.** Riporterebbe in vista ciò che si era appena tolto.

## Conseguenze

- Il titolo di una finestra ha meno spazio: i pulsanti sono tre.
- Un programma non sa di essere ridotto a icona, e continua a preparare immagini che nessuno vede.
- Un'applicazione che chiede qualcosa mentre è ridotta a icona non torna in vista da sola.
- Nessuna animazione mentre la finestra si riduce.

## Verifica

Su Linux: focus, ritorno al posto di prima, più finestre ridotte, scrivania esclusa, 60000 azioni casuali. In QEMU, scenario `desktop`: tastiera, pulsante, menu Finestre, panoramica e dock, con ogni punto dello schermo uguale a quello atteso.
