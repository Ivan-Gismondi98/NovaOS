# 0269 — Finestre chiuse dalle anteprime, e anteprime dalla tastiera

- **Stato:** Seconda tappa del piano delle anteprime, sviluppata con la delega del 29 dicembre 2026; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, con la delega ad accettare le scelte consigliate
- **Riferimenti:** [anteprime dal dock](0255-anteprime-dal-dock.md), [barra e dock](0102-barra-dock-e-ripartenza.md)

## Contesto

Dalle anteprime si poteva solo portare davanti una finestra. Per chiuderne una bisognava prima raggiungerla, anche se era ridotta a icona o in un altro desktop. Chi usa solo la tastiera non arrivava alle anteprime.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Pulsante per chiudere | Sempre visibile sotto a ogni anteprima, a destra; a sinistra la nota sul desktop | Sopra all'immagine non si può: la disegna il servizio grafico. Se comparisse solo al passaggio, la tastiera non lo troverebbe |
| Dopo averne chiusa una | Il pannello resta per le altre; si chiude con l'ultima, e se cambia posto un'icona del dock | Spesso se ne chiudono più di una |
| Finestra che non si chiude entro 2 secondi | Viene portata davanti | Di solito chiede se salvare, e ridotta a icona o in un altro desktop non si vedrebbe |
| Dal dock con la tastiera | Freccia in su con il dock in basso, a destra con il dock a sinistra | È la direzione in cui compare il pannello |
| Applicazione senza finestre | Quella freccia non fa nulla | Le altre scelgono un'altra icona |
| Nel pannello | Frecce tra le anteprime, Tab anche per i pulsanti, Invio, Esc per tornare al dock | Come nella panoramica |
| Altrove con il mouse, o un'altra finestra | Il pannello si chiude | Chi l'ha aperto con la tastiera è già altrove |

La chiusura è una richiesta, come quella del pulsante della finestra: decide il programma, e ciò che non è salvato non va perso.

## Protocollo grafico

Nessuna richiesta nuova. `TakeKeyboard` per una superficie appena aperta ora vale da quando si vede; prima non aveva effetto. Resta riservata alla scrivania.

## Conseguenze

- Il pannello è un po' più alto.
- Con il dock in basso la freccia in su non passa più all'icona precedente: lo fanno sinistra e Maiusc+Tab. Lo stesso vale per la destra con il dock a sinistra.

## Verifica

Su Linux, prove di `nova-desktop` (chiusura, attesa, frecce, ritorno al dock, clic altrove) e di `nova-window-manager` (tastiera a una superficie appena aperta). In QEMU lo scenario `anteprime` chiude una finestra con il mouse e una con la tastiera, con il dock in basso e a sinistra.
