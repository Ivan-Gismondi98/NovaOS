# Finestre

Come i programmi mostrano finestre e ricevono l'input. Le scelte e i motivi sono nelle decisioni [0050](../decisions/0050-finestre.md) e [0062](../decisions/0062-servizio-grafico.md).

| Crate | Contenuto |
|---|---|
| `display/nova-display-protocol` | Messaggi tra programmi e servizio grafico |
| `display/nova-display-client` | Uso del servizio da un programma: finestra, immagini, eventi |
| `graphics/nova-window-manager` | Regole delle finestre e dell'input, senza accesso al sistema |
| `graphics/nova-renderer` | Disegno di testo, forme e icone |
| `graphics/nova-compositor` | Composizione dello schermo: sfondo, cornici, ombre e contenuti |
| `graphics/nova-graphics-server` | Il servizio: canali dei programmi, memorie delle finestre e driver degli schermi |

![Due programmi di prova nello scenario `finestre`](../design/prototipo/nova-os-finestre.jpg)

**NOVA OS mostra le finestre, ma non si possono ancora usare:** mouse, tastiera e tocco arrivano al servizio con la tappa 12.6.

## Vita di una finestra

1. Il programma chiede una finestra con `Open` e riceve `Configured`: dimensioni in punti e ingrandimento.
2. Crea una memoria condivisa per due immagini, calcolata da `Layout`, e la consegna con `Attach`.
3. Disegna un'immagine e la presenta con `Present`, indicando le zone cambiate. Solo ora la finestra compare.
4. `Shown` indica che l'immagine è sullo schermo, `Released` che quella precedente si può di nuovo modificare.
5. A ogni nuovo `Configured`, per esempio durante un ridimensionamento, riparte dal punto 2.

`CloseRequested` è una richiesta dell'utente: il programma può prima chiedere se salvare, poi invia `Close`.

## Collegamento

Il gestore dei servizi avvia il servizio, che è l'unico a ricevere il driver degli schermi. Chi apre le sessioni ottiene un canale di controllo; da questo la sessione chiede un canale per ogni programma che avvia. Un programma riceve solo il proprio canale: non può crearne altri, vedere altre finestre o raggiungere lo schermo.

Quando un programma termina o invia una richiesta errata il canale si chiude e le sue finestre scompaiono. Se si interrompe il driver, le finestre attendono quello nuovo.

## Composizione

- A ogni aggiornamento dello schermo si ridisegnano solo le zone cambiate, partendo dalla finestra davanti. Ciò che è coperto non si calcola.
- Dove il contenuto di una finestra è trasparente si vede il colore del tema, mai ciò che sta sotto.
- Lo sfondo è quello del tema, letto dalla cartella `sfondi` del volume di sistema. Se manca o non si legge resta un colore uniforme.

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
- 60000 azioni casuali di quattro programmi e dell'utente;
- composizione: dopo ogni cambiamento lo schermo ridisegnato a zone coincide con uno ridisegnato per intero.

In QEMU, scenario `finestre`. Programmi separati aprono finestre nel sistema completo e `cargo nova` confronta ogni punto dello schermo con l'immagine disegnata su Linux dallo stesso codice:

- due finestre sovrapposte, una con un contenuto trasparente;
- un programma interrotto con la finestra aperta;
- richieste sconosciute, troncate, con memorie troppo piccole, illeggibili o di altro tipo, e la stessa immagine presentata due volte;
- un programma che non legge i propri eventi e uno che invia richieste senza sosta, mentre un altro mostra 21 immagini;
- una sola zona aggiornata, poi la chiusura di tutte le finestre.

Lo schermo resta quello atteso in ogni passo. Le immagini restano in `target/nova/nova-finestre-*.ppm`.

## Limiti attuali

- Mancano l'input reale e il riconoscimento dei gesti di sistema.
- Il tema è sempre NOVA Pure e le finestre sono opache: la scelta del tema e la trasparenza arrivano con le Impostazioni (Fase 13).
- Una finestra visibile su due schermi con ingrandimenti diversi appare meno nitida su uno dei due.
- Si usa una sola scheda grafica. Più schermi sono previsti dal codice, ma si provano nella tappa 12.8.
- Se si interrompe il servizio, i programmi perdono le finestre.
- La ripresa dopo un driver interrotto e l'uso dello schermo del firmware sono scritti ma non ancora provati nel sistema completo: spettano alla tappa 12.7.
- I tempi su un computer reale non sono ancora misurati.
- Mancano finestre di dialogo legate a un'altra, menu fuori dai bordi, riduzione a icona e affiancamento.
