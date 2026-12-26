# 0055 — Schermi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** il responsabile del progetto, come tappa 12.2 del piano della Fase 12; i dettagli da Claude, con le opzioni consigliate
- **Riferimenti:** specifica, Fase 12; decisioni [0013](0013-gestore-dei-dispositivi.md), [0050](0050-finestre.md) e [0054](0054-memoria-condivisa-grande.md)

## Contesto

Il servizio grafico compone le finestre in memoria. Serve un driver isolato che porti il risultato sullo schermo, uguale per la scheda virtuale di oggi e per quelle di domani.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Immagini | Memoria condivisa del client, letta dalla scheda | Nessuna copia nel driver |
| Aggiornamento | Zone indicate dal client, una risposta per ognuna | Il servizio grafico ridisegna solo ciò che cambia e sa quando riusare la memoria |
| Memorie per schermo | Una | VirtIO copia la zona prima di mostrarla: due servirebbero solo a schede che leggono di continuo |
| Punti | Un solo formato, a 32 bit | È quello di quasi tutte le schede e dello schermo di avvio |
| Proprietario | Un client per tutti gli schermi | Unire più programmi spetta al servizio grafico |
| Puntatore | Sovrapposto dalla scheda, se ne è capace | Si muove senza ridisegnare nulla |
| Cambiamenti | Un evento, poi si rilegge la descrizione | Più cambiamenti ravvicinati si riducono all'ultimo |
| Frequenza e misure | Lette dai dati EDID, se validi | Servono a scegliere l'ingrandimento e a valutare la fluidità |

## Conseguenze

- Una scheda fisica che legge la memoria di continuo mostrerebbe immagini a metà: richiederà due memorie e l'indicazione dell'istante di scambio. Il protocollo ha una versione per questo.
- Chi si collega subito dopo un altro può ricevere `BUSY` per qualche istante e deve riprovare.

## Alternative

- **Comporre le finestre nel driver:** meno passaggi, ma ogni driver dovrebbe conoscerle.
- **Consegnare al client i registri della scheda:** più veloce, ma un errore del servizio grafico la bloccherebbe.

## Verifica

Test di `nova-screen` e scenario `schermo`. Uso e limiti sono in [Schermi](../drivers/schermi.md).
