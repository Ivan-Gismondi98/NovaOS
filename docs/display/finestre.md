# Finestre

Come i programmi mostrano finestre e ricevono l'input. Le scelte e i motivi sono nelle decisioni [0050](../decisions/0050-finestre.md), [0062](../decisions/0062-servizio-grafico.md) e [0075](../decisions/0075-input-delle-finestre.md).

| Crate | Contenuto |
|---|---|
| `display/nova-display-protocol` | Messaggi tra programmi e servizio grafico |
| `display/nova-display-client` | Uso del servizio da un programma: finestra, immagini, eventi |
| `graphics/nova-window-manager` | Regole delle finestre e dell'input, senza accesso al sistema |
| `graphics/nova-input-manager` | Da tastiere, mouse e schermi tattili alle finestre: puntatore, caratteri, scorciatoie e gesti |
| `graphics/nova-renderer` | Disegno di testo, forme e icone |
| `graphics/nova-compositor` | Composizione dello schermo: sfondo, cornici, ombre e contenuti |
| `graphics/nova-graphics-server` | Il servizio: canali dei programmi, memorie delle finestre, driver degli schermi e di input |

![Due programmi di prova nello scenario `finestre`](../design/prototipo/nova-os-finestre.jpg)

## Vita di una finestra

1. Il programma chiede una finestra con `Open` e riceve `Configured`: dimensioni in punti e ingrandimento.
2. Crea una memoria condivisa per due immagini, calcolata da `Layout`, e la consegna con `Attach`.
3. Disegna un'immagine e la presenta con `Present`, indicando le zone cambiate. Solo ora la finestra compare.
4. `Shown` indica che l'immagine è sullo schermo, `Released` che quella precedente si può di nuovo modificare.
5. A ogni nuovo `Configured`, per esempio durante un ridimensionamento, riparte dal punto 2.

`CloseRequested` è una richiesta dell'utente: il programma può prima chiedere se salvare, poi invia `Close`.

## Collegamento

Il gestore dei servizi avvia il servizio, che è l'unico a ricevere i driver degli schermi, delle tastiere, dei mouse e del tocco. Chi apre le sessioni ottiene un canale di controllo; da questo la sessione chiede un canale per ogni programma che avvia. Un programma riceve solo il proprio canale: non può crearne altri, vedere altre finestre o raggiungere lo schermo.

Quando un programma termina o invia una richiesta errata il canale si chiude e le sue finestre scompaiono. Se si interrompe il driver, le finestre attendono quello nuovo.

## Composizione

- A ogni aggiornamento dello schermo si ridisegnano solo le zone cambiate, partendo dalla finestra davanti. Ciò che è coperto non si calcola.
- Dove il contenuto di una finestra è trasparente si vede il colore del tema, mai ciò che sta sotto.
- Lo sfondo è quello del tema, letto dalla cartella `sfondi` del volume di sistema. Se manca o non si legge resta un colore uniforme.

## Finestre

- La barra del titolo, con i pulsanti per ingrandire e chiudere, appartiene al servizio. Una parte resta sempre raggiungibile, anche dopo aver scollegato uno schermo.
- Un clic porta la finestra davanti e le assegna la tastiera.
- Un doppio clic sulla barra ingrandisce la finestra o la riporta com'era.
- Una finestra ingrandita si stacca trascinando la barra di almeno 8 punti.
- Ogni schermo ha il proprio ingrandimento: quando una finestra cambia schermo, il programma riceve una nuova configurazione e la ridisegna nitida.
- Passare a un'altra finestra, spostarla, ridimensionarla, ingrandirla e chiuderla è possibile anche senza puntatore, vedere [Tastiera](#tastiera).

## Input

- Un programma riceve solo l'input delle proprie finestre, con posizioni relative al contenuto.
- Durante una pressione gli eventi restano alla finestra in cui è iniziata, anche fuori dai suoi bordi. Lo stesso vale per il tocco, finché l'ultimo dito non si alza.
- Quando il sistema riconosce un proprio gesto, il programma riceve `Cancelled` e non ne vede il seguito.
- Se il focus passa altrove, i tasti premuti vanno considerati rilasciati.

Il puntatore ha una forma scelta dal programma tra quelle di `Cursor`, disegnate dal sistema. Compare con il primo movimento del mouse e sparisce quando si tocca lo schermo.

## Tastiera

La disposizione è quella italiana: AltGr scrive `[ ] { } @ # €`, più `` ` `` con `'` e `~` con `ì`. Un tasto tenuto premuto si ripete dopo mezzo secondo. I programmi ricevono i tasti fisici e, a parte, i caratteri.

| Tasti | Effetto |
|---|---|
| Alt+Tab | Passa a un'altra finestra |
| Sistema+Su | Ingrandisce la finestra o la riporta com'era |
| Alt+F7 | Sposta la finestra con le frecce |
| Alt+F8 | Ridimensiona la finestra con le frecce |
| Alt+F4 | Chiede di chiudere la finestra |
| Ctrl+Alt+Esc | Torna al profilo predefinito dei gesti |

Con Alt+F7 e Alt+F8 ogni freccia vale 16 punti, 1 con Maiusc. Invio conferma, Esc annulla. Le scorciatoie del sistema non arrivano ai programmi. L'elenco completo, i profili e i gesti sono in [NOVA Interaction Engine](../design/NOVA_INTERACTION_ENGINE.md).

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

In QEMU, scenario `interazione`. `cargo nova` usa due finestre come farebbe una persona, e controlla ogni punto dello schermo, la forma e la posizione del puntatore e ciò che i programmi ricevono:

- mouse: finestra portata davanti e trascinata, angolo ridimensionato, doppio clic sul titolo, pulsanti del titolo, clic e rotellina nel contenuto;
- sola tastiera: lettere accentate, maiuscole, AltGr, ripetizione, cambio di finestra, ingrandimento, spostamento, ridimensionamento e chiusura;
- tocco: contenuto, trascinamento del titolo, quattro dita verso l'alto. Il programma non vede la fine del gesto;
- nessuna scorciatoia del sistema raggiunge i programmi.

## Limiti attuali

- I gesti e le scorciatoie che riguardano la Desktop Shell, come la panoramica, vengono riconosciuti ma non hanno ancora effetto (Fase 13).
- Disposizione della tastiera, velocità del mouse e profilo dei gesti non si possono ancora scegliere. I tasti morti e la composizione dei caratteri mancano.
- Il puntatore di attesa è fermo.
- Il tema è sempre NOVA Pure e le finestre sono opache: la scelta del tema e la trasparenza arrivano con le Impostazioni (Fase 13).
- Una finestra visibile su due schermi con ingrandimenti diversi appare meno nitida su uno dei due.
- Si usa una sola scheda grafica. Più schermi sono previsti dal codice, ma si provano nella tappa 12.8.
- Se si interrompe il servizio, i programmi perdono le finestre.
- La ripresa dopo un driver interrotto, il distacco di un mouse o di una tastiera e l'uso dello schermo del firmware, con il puntatore disegnato dal servizio, sono scritti ma non ancora provati nel sistema completo: spettano alla tappa 12.7.
- I tempi su un computer reale non sono ancora misurati.
- Mancano finestre di dialogo legate a un'altra, menu fuori dai bordi, riduzione a icona e affiancamento.
