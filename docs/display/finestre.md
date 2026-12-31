# Finestre

Come i programmi mostrano finestre e ricevono l'input. Le scelte e i motivi sono nelle decisioni [0050](../decisions/0050-finestre.md), [0062](../decisions/0062-servizio-grafico.md), [0075](../decisions/0075-input-delle-finestre.md) e [0076](../decisions/0076-riservatezza-e-guasti-delle-finestre.md).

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

Il gestore dei servizi avvia il servizio, che è l'unico a ricevere i driver degli schermi, delle tastiere, dei mouse e del tocco. Ogni programma riceve un **ingresso**, `Door`, e da questo ottiene il proprio canale:

| Chi risponde all'ingresso | A chi | Che cosa consegna |
|---|---|---|
| Programma iniziale | Sessione | Un canale di controllo, che crea quelli dei programmi |
| [Gestore delle applicazioni](../apps/gestore-delle-applicazioni.md) | Scrivania e applicazioni | Un canale con il nome del programma e i diritti concessi dall'utente |

Con il proprio canale un programma non può crearne altri, vedere altre finestre o raggiungere lo schermo.

Insieme alla richiesta di un canale il gestore delle applicazioni consegna il processo dell'applicazione, senza diritti su di esso. Il servizio indica al kernel quello della finestra che riceve la tastiera, che il [profilo Giochi](../kernel/thread.md#profili-di-sistema) favorisce. A schermo bloccato non può farlo.

Quando un programma termina o invia una richiesta errata il canale si chiude e le sue finestre scompaiono.

## Guasti

| Che cosa si interrompe | Che cosa succede |
|---|---|
| Driver dello schermo | Le finestre restano dove sono e si rivedono con il driver nuovo. I programmi non se ne accorgono |
| Driver di un mouse o di una tastiera | I tasti premuti si considerano rilasciati. Il dispositivo riprende con il driver nuovo |
| Scrivania | Le finestre restano aperte e utilizzabili, e [la scrivania riparte](../apps/scrivania.md#se-si-interrompe) |
| Servizio grafico | I canali si chiudono. Ogni programma ne chiede un altro al proprio ingresso, con `Door::open`, e riapre la finestra con `Window::reopen`: ritrova titolo, dimensioni e diritti. Il posto è quello di una finestra appena aperta, anche se la scrivania torna dopo |

## Appunti e immagini dello schermo

| Operazione | Permesso | Condizioni |
|---|---|---|
| Copiare un testo | Nessuno | L'utente sta usando il programma. Al massimo 1 MiB |
| Incollare | `appunti`. Non serve per ciò che il programma stesso ha copiato, né per una lettura subito dopo Ctrl+V | L'utente sta usando il programma |
| Leggere uno schermo | `schermo` | Una immagine per volta |

Chi chiede fornisce la memoria. La risposta è un evento: `Pasted`, `Captured` oppure `Denied` con il motivo.

L'immagine è quella dell'intero schermo, senza puntatore. Per almeno 3 secondi compare in alto l'avviso che il programma sta leggendo lo schermo, che nell'immagine non c'è. Nessuna finestra lo può coprire.

![Avviso mentre un'applicazione di prova legge lo schermo](../design/prototipo/nova-os-avviso.jpg)

Il servizio vede Ctrl+V prima del programma: è l'utente a volere che legga gli appunti, e solo quella volta. Le scelte sono nella [decisione 0151](../decisions/0151-selezione-e-appunti-nei-campi.md).

In una finestra di `cargo nova desktop` gli appunti sono [in comune con Windows](../development/build-e-test.md#copiare-e-incollare-con-windows): il servizio li chiede al driver `appunti` solo quando un programma incolla con il permesso o dopo Ctrl+V. Le scelte sono nella [decisione 0317](../decisions/0317-appunti-in-comune-con-il-computer.md).

Gli appunti restano nella memoria del servizio e si perdono alla fine della sessione. Un testo copiato con `CopyBriefly`, come fa [RustyVault](../apps/rustyvault.md) con le password, sparisce dopo un minuto.

Il servizio conserva anche i testi precedenti, tranne quelli copiati con `CopyBriefly`, per la [cronologia degli appunti](../apps/scrivania.md#cronologia-degli-appunti). Ne descrive l'inizio solo alla scrivania.

## Composizione

- A ogni aggiornamento dello schermo si ridisegnano solo le zone cambiate, partendo dalla finestra davanti. Ciò che è coperto non si calcola.
- Dove il contenuto di una finestra è trasparente si vede il colore del tema oppure, con la [trasparenza](../decisions/0105-trasparenza-delle-superfici.md), lo sfondo sfocato. Mai le altre finestre. Le superfici della scrivania lasciano vedere anche le finestre, ma solo attorno alla loro parte utile.
- Finestre, menu e notifiche compaiono con una breve [animazione](../decisions/0137-animazioni.md) e si [dissolvono](../decisions/0155-animazioni-di-chiusura.md) quando si chiudono o si cambia desktop, secondo la preferenza `movimento`. Tasti e clic funzionano da subito. Il blocco dello schermo non è animato.
- Lo sfondo è quello del tema, letto dalla cartella `sfondi` del volume di sistema. Se manca o non si legge resta un colore uniforme.

## Finestre

- Una finestra ingrandita lascia libero lo spazio di barra e dock; [a schermo intero](#schermo-intero) lo occupa. Le loro superfici stanno sopra a tutte le finestre, e solo la [scrivania](../apps/scrivania.md#superfici-della-scrivania) può averne.
- La barra del titolo, con i pulsanti per chiudere, ridurre a icona e passare a schermo intero, appartiene al servizio. Una parte resta sempre raggiungibile, anche dopo aver scollegato uno schermo.
- Un clic porta la finestra davanti e le assegna la tastiera.
- Un doppio clic sulla barra ingrandisce la finestra o la riporta com'era. [L'utente può scegliere altro](../design/NOVA_INTERACTION_SETTINGS.md), anche per il clic centrale e il destro.
- Una finestra ingrandita si stacca trascinando la barra di almeno 8 punti.
- Ogni schermo ha il proprio ingrandimento, che l'utente può [aumentare](../decisions/0170-ingrandimento.md): quando una finestra cambia schermo, il programma riceve una nuova configurazione e la ridisegna nitida.
- Passare a un'altra finestra, spostarla, ridimensionarla, ingrandirla e chiuderla è possibile anche senza puntatore, vedere [Tastiera](#tastiera).

## Desktop virtuali

Ogni finestra sta in un desktop, e se ne vede uno per volta. Le scelte sono nella [decisione 0132](../decisions/0132-desktop-virtuali.md).

- Ctrl+Sistema+Destra passa al desktop seguente, e dopo l'ultimo ne apre uno nuovo, fino a otto. Ctrl+Sistema+Sinistra torna indietro. Lo stesso fanno i gesti del profilo in uso.
- Un desktop vuoto si chiude quando lo si lascia.
- Il menu Finestre elenca le finestre di tutti i desktop, mostra quello scelto e sposta la finestra in uso. Con più di un desktop la barra indica il numero.
- Una finestra nascosta continua a funzionare, ma non riceve né input né focus. Se viene scelta dal dock o dal menu, il suo desktop torna visibile.
- Se la scrivania si interrompe, i desktop e le loro finestre restano com'erano.

Solo la scrivania conosce i desktop e può spostare le finestre: per le applicazioni è una richiesta vietata.

## Panoramica

Sistema+Tab, il gesto del profilo in uso o il menu Finestre mostrano insieme le finestre del desktop. Un clic, un tocco o Invio porta davanti quella scelta; Esc chiude. In alto si passa a un altro desktop o se ne apre uno.

La scrivania dispone i riquadri con `ShowPreviews`, e il servizio grafico ci disegna le finestre: il loro contenuto non arriva alla scrivania. La richiesta vale solo per la panoramica, `Place::Free`, e per il pannello accanto al [dock](../apps/scrivania.md), `Place::Previews` e `Place::PreviewsAbove`, che non copre le finestre e non prende la tastiera, e per il dock stesso, che mostra quelle ridotte a icona. Un riquadro può lasciare libero un quadrato in basso a destra, dove la scrivania disegna l'icona dell'applicazione. Le scelte sono nelle decisioni [0133](../decisions/0133-panoramica.md), [0255](../decisions/0255-anteprime-dal-dock.md) e [0265](../decisions/0265-dock-in-tre-parti.md).

## Icona trascinata

Quando si trascina un'applicazione, la scrivania ne disegna l'icona in una superficie `Place::Carried`. Il servizio la tiene sotto al puntatore o al primo dito, senza darle input, e dice a barra e dock dove si trova la mano con `EventKind::CarriedMoved`. Per le applicazioni la superficie è vietata e l'evento non arriva mai. Le scelte sono nella [decisione 0266](../decisions/0266-applicazioni-trascinate-nel-dock.md).

Una finestra può lasciar uscire ciò che si trascina con `Request::Carry`, solo mentre ha il puntatore o un dito premuto. Fuori dai suoi bordi la scrivania ne sa il genere; il nome lo riceve se, dopo il rilascio, lo accetta nel dock. Se finisce sul Cestino elimina la finestra di partenza. Le scelte sono nella [decisione 0267](../decisions/0267-trascinare-dalle-finestre.md).

### Da una finestra all'altra

Testi e documenti possono arrivare anche alla finestra di un altro programma. Il servizio grafico non consegna nulla prima del rilascio:

1. La finestra sotto riceve `EventKind::CargoOver`, con il genere e la posizione, e risponde con `Request::AcceptCargo`. Se tace, non riceverà nulla.
2. Al rilascio chi parte riceve `EventKind::CargoWanted` e consegna il contenuto con `Request::GiveCargo`.
3. La finestra che aveva accettato riceve `EventKind::CargoLanded`, passa davanti e legge con `Request::ReadCargo`, una volta sola.

Con Esc, a schermo bloccato, o se una delle due finestre si chiude, il contenuto si perde. Lo provano `cargo test --package nova-window-manager`, dalla cartella `graphics`, e lo scenario `trascinamento`. Le scelte sono nella [decisione 0385](../decisions/0385-trascinamento-tra-applicazioni.md).

## Schermo intero

Il pulsante verde e F11 danno a una finestra tutto lo schermo. Barra, dock e barra del titolo spariscono, e tornano quando il puntatore si ferma mezzo secondo sul bordo, o quando li richiama un dito o la tastiera: in alto barra e titolo, sul lato del dock il dock. Compaiono sopra alla finestra, che non si muove: un clic dato di passaggio arriva sempre dove si è premuto. Lo stesso comando riporta la finestra com'era.

Vale per la finestra davanti a tutte: se ne arriva un'altra, barra e dock tornano. Un'applicazione non può chiederlo da sé. Le scelte sono nella [decisione 0268](../decisions/0268-schermo-intero.md).

## Schermo bloccato

Il servizio parte bloccato: mostra solo la [schermata di accesso](../services/identita.md#schermata-di-accesso) finché il programma iniziale non gli chiede di mostrare le finestre. Sistema+L o la voce "Blocca" del menu dell'utente lo bloccano di nuovo, e così dieci minuti senza usare il computer, o il tempo scelto nelle [preferenze](../services/preferenze.md). Le scelte sono nella [decisione 0134](../decisions/0134-accesso-e-blocco.md).

- Le finestre restano dove sono, ma non si disegnano, non ricevono input e perdono il focus. Lo stesso vale per barra, dock e notifiche.
- Cattura dello schermo e appunti sono rifiutati con il motivo `Locked`, qualunque sia il permesso.
- La superficie `Place::Center` è riservata alla schermata di accesso, che ha un proprio collegamento chiesto dal programma iniziale: né la scrivania né un'applicazione possono ottenerlo.
- Se il servizio si interrompe, quello nuovo riparte bloccato e chiede di nuovo che cosa mostrare.

## Schermo spento

Dopo quindici minuti senza usare il computer, o il tempo scelto nelle [preferenze](../services/preferenze.md), il servizio stacca l'immagine da ogni schermo. Finestre e programmi continuano. Le scelte sono nella [decisione 0171](../decisions/0171-spegnimento-dello-schermo.md).

## Schermi collegati

Un'applicazione che lo chiede riceve la misura, la frequenza e l'ingrandimento di ogni schermo in uso, e di nuovo a ogni cambiamento. Non riceve né il nome né il numero di serie del monitor.

## Finestre affiancate

Una finestra può occupare la metà sinistra o destra dello spazio lasciato da barra e dock: con Sistema e una freccia, o trascinandone la barra del titolo fino al bordo dello schermo. In alto si ingrandisce. Prima di lasciarla un riquadro mostra il posto che prenderà, `WindowManager::landing`; allontanandosi dal bordo non succede nulla.

La posizione precedente torna con gli stessi tasti o trascinando via la finestra. Le scelte sono nella [decisione 0136](../decisions/0136-finestre-affiancate.md).

## Pulsanti del titolo

Tre sfere di vetro: la rossa chiude, l'ambra riduce a icona, la verde passa a schermo intero e torna indietro. Stanno a sinistra del titolo, o a destra se l'utente lo sceglie nelle Impostazioni, sempre in quest'ordine. I simboli compaiono passandoci sopra; restano visibili con il contrasto aumentato, con il lettore dello schermo e dopo un tocco. Nelle finestre non in uso le sfere sono spente. Le scelte sono nella [decisione 0270](../decisions/0270-pulsanti-delle-finestre.md).

![Pulsanti delle finestre di NOVA OS: sfere rossa, ambra e verde con i simboli al passaggio del puntatore, la rossa premuta, e in NOVA Cosmic a destra del titolo, spente nella finestra non in uso](../design/prototipo/nova-os-pulsanti.jpg)

*Schermate reali in QEMU, ritagliate e ingrandite: puntatore su Riduci, pressione su Chiudi e, sotto, i pulsanti a destra in una finestra non in uso e in quella in uso.*

## Finestre ridotte a icona

Con il pulsante ambra del titolo, il secondo dei tre, o con Sistema+Giù, una finestra sparisce ma il suo programma continua a lavorare. Torna dov'era dal dock, dal menu Finestre o dalla panoramica. Non si disegna e non riceve input. Le scelte sono nella [decisione 0173](../decisions/0173-finestre-ridotte-a-icona.md).

## Input

- Un programma riceve solo l'input delle proprie finestre, con posizioni relative al contenuto.
- Durante una pressione gli eventi restano alla finestra in cui è iniziata, anche fuori dai suoi bordi. Lo stesso vale per il tocco, finché l'ultimo dito non si alza.
- I gesti con tre o più dita li riconosce un servizio a parte, il [Gesture Manager](../design/NOVA_GESTURE_MANAGER.md). Quando il sistema riconosce un proprio gesto, il programma riceve `Cancelled` e non ne vede il seguito.
- Se il focus passa altrove, i tasti premuti vanno considerati rilasciati.

Il puntatore ha una forma scelta dal programma tra quelle di `Cursor`, disegnate dal sistema. Compare con il primo movimento del mouse e sparisce quando si tocca lo schermo.

## Tastiera

La disposizione è italiana, americana, britannica, francese, spagnola o tedesca, [a scelta dell'utente](../design/NOVA_INTERACTION_SETTINGS.md#disposizione-dei-tasti). In quella italiana AltGr scrive `[ ] { } @ # €`, più `` ` `` con `'` e `~` con `ì`. Un tasto tenuto premuto si ripete dopo mezzo secondo; se il servizio grafico è in ritardo legge prima gli eventi arrivati, così un tasto già rilasciato non si ripete. I programmi ricevono i tasti fisici e, a parte, i caratteri.

| Tasti | Effetto |
|---|---|
| Alt+Tab | Passa a un'altra finestra visibile, o richiama l'ultima ridotta a icona |
| Sistema+L | Blocca lo schermo |
| Sistema+Tab | Apre la panoramica |
| Sistema+Su | Ingrandisce la finestra o la riporta com'era |
| F11 | Schermo intero, o torna com'era |
| Sistema+Giù | [Riduce a icona](#finestre-ridotte-a-icona) la finestra |
| Sistema+Sinistra, Sistema+Destra | [Affianca](#finestre-affiancate) la finestra a un lato, o la riporta com'era |
| Alt+F7 | Sposta la finestra con le frecce |
| Alt+F8 | Ridimensiona la finestra con le frecce |
| Alt+F4 | Chiede di chiudere la finestra |
| Sistema+B, Sistema+T | Passa alla barra o al dock |
| Sistema+N, Sistema+A | Apre le [notifiche](../apps/scrivania.md#notifiche) o i [Controlli rapidi](../apps/scrivania.md#controlli-rapidi) |
| Ctrl+Alt+Esc | Torna al profilo predefinito dei gesti |
| Ctrl+Sistema+Invio | Accende o spegne il [lettore dello schermo](../design/componenti.md#lettore-schermo), anche prima dell'accesso |

Con Alt+F7 e Alt+F8 ogni freccia vale 16 punti, 1 con Maiusc. Invio conferma, Esc annulla. Le scorciatoie del sistema non arrivano ai programmi. L'elenco completo, i profili e i gesti sono in [NOVA Interaction Engine](../design/NOVA_INTERACTION_ENGINE.md).

## Limiti

| Risorsa | Limite |
|---|---|
| Programmi collegati | 16 |
| Finestre | 64 in tutto, 32 per programma |
| Lato di una finestra | 8192 pixel |
| Ingrandimento | Dal 100% al 400% |
| Eventi di input in attesa | 512 per programma |
| Appunti | 1 MiB di testo |
| Schermi | Quanti ne ha la scheda, finché bastano 218 MiB: due in 4K. Quelli che non ci stanno restano spenti |
| Memoria di un programma con finestre | Fino a 128 MiB, occupati solo quando servono |

## Prove

Su Linux:

- messaggi completi, troncati e casuali; titoli ingannevoli;
- sequenza delle immagini, cambi di memoria e richieste errate;
- focus, ordine, trascinamenti dentro e fuori dalle finestre, tocco, sola tastiera;
- due schermi con ingrandimenti diversi, uno dei quali viene scollegato;
- programmi che non leggono, non rispondono, chiedono senza fine o terminano durante un trascinamento;
- appunti e immagini dello schermo con e senza permesso, in uso e in secondo piano;
- 60000 azioni casuali di quattro programmi e dell'utente;
- composizione: dopo ogni cambiamento lo schermo ridisegnato a zone coincide con uno ridisegnato per intero, anche con l'avviso, il puntatore e la trasparenza.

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
- tocco: contenuto, trascinamento del titolo, quattro dita verso l'alto. Il programma non vede la fine del gesto. Dopo un guasto del servizio dei gesti le finestre restano com'erano e il gesto torna a funzionare;
- nessuna scorciatoia del sistema raggiunge i programmi.

In QEMU, scenario `riservatezza`, con la vera sessione, una scrivania di prova e un'applicazione installata:

- senza permesso l'applicazione non legge né lo schermo né gli appunti; dopo la scelta dell'utente legge entrambi;
- l'immagine letta è uguale, punto per punto, a quella attesa dello schermo; l'avviso compare e poi sparisce;
- si interrompono, uno dopo l'altro, il driver dello schermo, il servizio grafico e il driver della tastiera. Ogni volta lo schermo torna quello atteso e la finestra si può ingrandire, leggere o usare con la tastiera. Dopo il guasto del servizio i permessi sono gli stessi e gli appunti sono vuoti.

I guasti vengono da due driver di prova, che contengono quelli veri: si interrompono quando il puntatore arriva in un angolo o quando si preme F12. Un altro angolo fa dichiarare uno schermo impossibile, che interrompe il servizio.

Scenario `finestre-firmware`: gli stessi programmi su uno schermo preparato dal firmware, senza una scheda grafica con un proprio driver. Il puntatore disegnato dal servizio segue il mouse e non compare nell'immagine letta.

Scenario `due-schermi`: gli stessi programmi con un secondo schermo, collegato, scollegato e sostituito a computer acceso. QEMU dichiara la stessa densità per tutti gli schermi, quindi è il driver di prova a dichiarare il secondo più denso:

- la finestra passa dallo schermo al 100% a quello al 150%, anche a cavallo dei due; ogni punto di entrambi coincide con quello atteso, quindi il testo viene ridisegnato e non ingrandito;
- scollegato il secondo schermo, la finestra torna intera sul primo;
- uno schermo troppo grande per la memoria resta spento, e l'altro continua a funzionare;
- un avviso della scheda che arriva quando le dimensioni sono di nuovo quelle di prima non interrompe gli schermi;
- i due schermi passano al 4K uno dopo l'altro e restano entrambi in uso.

Scenario `schermo-riserva`: come `finestre-firmware`, con una seconda scheda che si guasta. Una finestra aperta mentre non c'è uno schermo prende posto al centro appena ne arriva uno.

Scenario `tempi-finestre`: quanto impiega il servizio a mostrare una finestra trascinata o ridisegnata, in Full HD e in 4K. I valori contano solo su un computer reale, con `--kvm`. Il riepilogo dei requisiti è in [Fase 12: verifica dei criteri](verifica-fase-12.md).

## Limiti attuali

- La velocità della rotellina non si può ancora scegliere. Le disposizioni della tastiera sono sei, tutte per l'alfabeto latino.
- Il puntatore di attesa è fermo.
- Una finestra visibile su due schermi con ingrandimenti diversi appare meno nitida su uno dei due.
- Gli schermi stanno sempre uno accanto all'altro, da sinistra a destra nell'ordine della scheda: disposizione e ingrandimento di ciascuno non si possono ancora scegliere.
- Una finestra tornata sul primo schermo ci resta, anche quando il secondo viene ricollegato.
- Si usa una sola scheda grafica alla volta.
- Dopo un guasto del servizio la posizione delle finestre, il loro ordine e l'ingrandimento a tutto schermo si perdono.
- È provata l'interruzione del driver di una tastiera, non ancora il distacco fisico: un dispositivo collegato a computer acceso non viene riconosciuto.
- Un permesso ritirato vale dal prossimo avvio del programma. Gli appunti contengono solo testo.
- La lettura riguarda uno schermo intero: non si può scegliere una sola finestra.
- Il servizio grafico riserva 218 MiB, anche con un solo schermo: con meno di 1 GB di memoria i programmi con finestre possono non trovare posto.
- Se la memoria finisce mentre un programma lavora, quel programma può interrompersi. Prima il sistema chiede a tutti di liberare ciò che possono preparare di nuovo: `nova-ui` lascia l'immagine della finestra, le icone e i testi disposti (decisione [0289](../decisions/0289-applicazioni-che-liberano-memoria.md)). Se anche così restano meno di 32 MiB le applicazioni nuove non partono, e la scrivania lo dice (decisione [0210](../decisions/0210-memoria-delle-applicazioni.md)).
- I [tempi](verifica-fase-12.md#tempi) sono misurati su un computer reale, ma non alla frequenza di 144 Hz del suo monitor.
- I [componenti](../design/componenti.md) mostrano menu e domande solo dentro la finestra.
- Mancano finestre di dialogo legate a un'altra e menu fuori dai bordi. Le finestre si affiancano solo a due a due.
