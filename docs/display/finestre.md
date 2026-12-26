# Finestre

Come i programmi mostrano finestre e ricevono l'input. Le scelte e i motivi sono nella decisione [0048](../decisions/0048-finestre.md).

| Crate | Contenuto |
|---|---|
| `display/nova-display-protocol` | Messaggi tra programmi e servizio grafico |
| `graphics/nova-window-manager` | Regole delle finestre e dell'input, senza accesso al sistema |

**Il servizio grafico non esiste ancora:** NOVA OS non mostra finestre. Queste due librerie sono la parte che non dipende da driver e kernel, e per ora si provano solo su Linux.

## Vita di una finestra

1. Il programma chiede una finestra con `Open` e riceve `Configured`: dimensioni in punti e ingrandimento.
2. Crea una memoria condivisa per due immagini, calcolata da `Layout`, e la consegna con `Attach`.
3. Disegna un'immagine e la presenta con `Present`, indicando le zone cambiate. Solo ora la finestra compare.
4. `Shown` indica che l'immagine è sullo schermo, `Released` che quella precedente si può di nuovo modificare.
5. A ogni nuovo `Configured`, per esempio durante un ridimensionamento, riparte dal punto 2.

`CloseRequested` è una richiesta dell'utente: il programma può prima chiedere se salvare, poi invia `Close`.

## Finestre

- La barra del titolo, con i pulsanti per ingrandire e chiudere, appartiene al servizio. Una parte resta sempre raggiungibile, anche dopo aver scollegato uno schermo.
- Un clic porta la finestra davanti e le assegna la tastiera.
- Una finestra ingrandita si stacca trascinando la barra di almeno 8 punti.
- Ogni schermo ha il proprio ingrandimento: quando una finestra cambia schermo, il programma riceve una nuova configurazione e la ridisegna nitida.
- Passare a un'altra finestra, spostarla, ridimensionarla, ingrandirla e chiuderla è possibile anche senza puntatore. Le scorciatoie si assegnano nel servizio.

## Input

- Un programma riceve solo l'input delle proprie finestre, con posizioni relative al contenuto.
- Durante una pressione gli eventi restano alla finestra in cui è iniziata, anche fuori dai suoi bordi. Lo stesso vale per il tocco, finché l'ultimo dito non si alza.
- Quando il sistema riconosce un proprio gesto, il programma riceve `Cancelled` e non ne vede il seguito.
- Se il focus passa altrove, i tasti premuti vanno considerati rilasciati.

## Limiti

| Risorsa | Limite |
|---|---|
| Programmi collegati | 16 |
| Finestre | 64 in tutto, 32 per programma |
| Lato di una finestra | 8192 pixel |
| Ingrandimento | Dal 100% al 400% |
| Eventi di input in attesa | 512 per programma |

## Prove

Su Linux:

- messaggi completi, troncati e casuali; titoli ingannevoli;
- sequenza delle immagini, cambi di memoria e richieste errate;
- focus, ordine, trascinamenti dentro e fuori dalle finestre, tocco, sola tastiera;
- due schermi con ingrandimenti diversi, uno dei quali viene scollegato;
- programmi che non leggono, non rispondono, chiedono senza fine o terminano durante un trascinamento;
- 60000 azioni casuali di quattro programmi e dell'utente.

## Limiti attuali

- Mancano il disegno delle finestre, il collegamento con driver e canali e il riconoscimento dei gesti di sistema.
- Mancano finestre di dialogo legate a un'altra, menu fuori dai bordi, riduzione a icona e affiancamento.
