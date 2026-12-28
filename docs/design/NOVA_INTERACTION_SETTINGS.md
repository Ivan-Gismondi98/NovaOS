# Impostazioni di interazione

Le pagine "Interazione e gesti" e "Tastiera" di [RustySettings](../apps/impostazioni.md). I requisiti sono nella REV17, cap. 3 e 8, le scelte nelle decisioni [0130](../decisions/0130-gesti-scelti-dall-utente.md) e [0157](../decisions/0157-scorciatoie-scelte-dall-utente.md).

![Pagina "Interazione e gesti" di NOVA OS: elenco dei gesti in NOVA Pure e scelta di un'operazione in NOVA Deep Blue](prototipo/nova-os-gesti.jpg)

*Schermate reali in QEMU, affiancate.*

## Che cosa si può scegliere

| Voce | Nome nel file | Valori | Iniziale |
|---|---|---|---|
| Profilo | `profilo` | `standard`, `macos`, `tocco`, `minimo` | `standard` |
| Scorrimento naturale | `scorrimento-naturale` | `attivo`, `spento` | Dal profilo |
| Velocità del puntatore | `velocita-puntatore` | Da `25%` a `300%` ([decisione 0201](../decisions/0201-velocita-del-puntatore.md)) | `100%` |
| Tempo del doppio clic | `doppio-clic` | Millisecondi | `500` |
| Durata delle pressioni | `durate` | Da `100%` a `500%` | `100%` |
| Movimento tollerato | `movimento` | Da `100%` a `500%` | `100%` |
| Solo gesti semplici | `solo-gesti-semplici` | `attivo`, `spento` | `spento` |
| Tre o quattro dita, in quattro direzioni | `gesto` | Una delle dodici operazioni | Dal profilo |
| Pressione prolungata su dock e barra | `pressione` | Una delle sette operazioni | Modifica disposizione |
| Tempo della pressione | `tempo-pressione` | Da 500 a 10000 millisecondi | `3000` |
| Continuando a premere | `pressione-lunga` | Una delle sette operazioni | Nessuna azione |
| Tempo in più | `tempo-pressione-lunga` | Da 500 a 10000 millisecondi | `3000` |
| Doppio clic, clic centrale e clic destro sul titolo | `titolo` | Una delle cinque operazioni | Il doppio clic ingrandisce |

Il file è `preferenze/<numero dell'utente>-gesti.txt`. Contiene soltanto le righe `velocita-puntatore`, `gesto`, `titolo`, `pressione`, `tempo-pressione` e le due del secondo grado che l'utente ha cambiato rispetto al profilo. Un profilo nuovo non cambia velocità del puntatore, durata, movimento e gesti semplici: dipendono dalla persona o dal suo mouse, non dal modo di lavorare.

## Profili salvati

"Profili salvati" conserva le scelte di adesso con un nome, in un file di testo nella cartella `Documenti/Profili` ([decisione 0178](../decisions/0178-profili-salvati.md)).

- Aprire un profilo mostra che cosa cambierebbe. Niente cambia finché non si preme "Usa questo profilo".
- Per portarlo su un altro computer si copia il file nella stessa cartella. RustyFiles serve anche a rinominarlo, duplicarlo ed eliminarlo.
- Velocità del puntatore, durata delle pressioni, movimento tollerato e gesti semplici non ne fanno parte: restano di chi usa il computer.
- Un file con una riga errata non si può usare, e la pagina dice quale.

## Scorciatoie

![Pagina Tastiera di NOVA OS: una combinazione già in uso in NOVA Pure, e l'elenco con una scorciatoia tolta in NOVA Deep Blue](prototipo/nova-os-tastiera.jpg)

*Schermate reali in QEMU, affiancate.*

La pagina "Tastiera" elenca ventuno operazioni del sistema. Di ognuna si può cambiare o togliere la scorciatoia, oppure riprendere quella iniziale.

- Si tiene premuto Sistema, Maiusc+Sistema, Ctrl+Sistema o Ctrl+Alt, insieme a una lettera o a una cifra. Con Ctrl o Alt da soli un'applicazione perderebbe le proprie, come Ctrl+C.
- Una combinazione già in uso non si toglie a un'altra operazione: la pagina dice quale la usa.
- I menu mostrano la scorciatoia scelta.
- Ctrl+Alt+Esc e Ctrl+Alt+Canc non si cambiano: la prima ripristina, la seconda blocca lo schermo.

Nel file ogni scorciatoia cambiata è una riga `tasti`, per esempio `tasti = launcher ctrl+alt+tasto:b` o `tasti = impostazioni nessuna`. File e messaggi arrivano a 1000 byte: chi cambiasse quasi tutte le scorciatoie e anche i gesti riceve un avviso, e resta ciò che aveva.

Se una versione nuova usa per ricerca o launcher una combinazione che l'utente aveva già dato ad altro, vale la scelta dell'utente ([decisione 0260](../decisions/0260-ricerca-sopra-alle-finestre.md#scorciatoie-già-cambiate)).

## Disposizione dei tasti

La stessa pagina sceglie tra tastiera italiana, americana, britannica, francese, spagnola, tedesca, polacca, greca, russa, ucraina, ebraica e araba (decisioni [0200](../decisions/0200-disposizione-della-tastiera.md), [0204](../decisions/0204-altre-tastiere-e-tasti-morti.md), [0246](../decisions/0246-greco-e-cirillico.md) e [0250](../decisions/0250-ebraico-e-arabo.md)). Vale dal tasto successivo, in ogni finestra e su tutte le tastiere collegate. Nel file è la riga `tastiera = americana`.

La schermata di accesso mostra la disposizione in uso, perché una password non si vede mentre si scrive, e un pulsante la cambia. A schermo bloccato quel cambio vale solo per la password: dopo, l'utente ritrova la propria.

I tasti morti della tastiera francese, spagnola, tedesca e greca mettono l'accento sulla lettera seguente. Con lo spazio si scrive il solo accento; un tasto che non scrive nulla, come una freccia, lo annulla.

### Lettere latine e altri alfabeti

![Pagina Tastiera di NOVA OS con dieci disposizioni e quella greca scelta: una parola greca nel campo di ricerca e il pulsante «Greca» nella barra](prototipo/nova-os-greco.jpg)

*Schermata reale in QEMU.*

Con la tastiera greca, russa, ucraina, ebraica o araba servono spesso anche le lettere latine, per esempio per un indirizzo o una password. **Ctrl+Sistema+Spazio** passa alla disposizione americana e poi torna a quella scelta. La barra mostra quale delle due è in uso, e un clic fa la stessa cosa.

Le altre scorciatoie non cambiano: Ctrl+C è dove le tastiere americane hanno la C.

### Da destra a sinistra

![Pagina Tastiera di NOVA OS, due volte: con la tastiera ebraica e con quella araba una parola comincia dal bordo destro del campo di ricerca, e il cursore è alla sua sinistra](prototipo/nova-os-ebraico-arabo.jpg)

*Schermata reale in QEMU.*

Un campo che comincia con una lettera ebraica o araba si riempie dal bordo destro. Le frecce seguono ciò che si vede: quella a sinistra va avanti. Backspace elimina sempre l'ultima lettera scritta. Le parole latine e i numeri in mezzo al testo restano da sinistra a destra.

Finestre, menu ed elenchi restano disposti da sinistra a destra.

## Dalla scelta al gesto

```text
Impostazioni ── cambia ──> preferenze ── avviso ──> programma iniziale ──> servizio grafico ──> servizio dei gesti
```

Tempo del doppio clic e movimento tollerato valgono per i titoli delle finestre e per i componenti di ogni applicazione. Arrivano dal servizio grafico con l'evento `PointingSet`, quando un'applicazione si apre e a ogni cambiamento: nessuna deve leggere le preferenze.

- La durata allunga la pressione prolungata sul dock e sulla barra e, in proporzione, il doppio clic.
- Il movimento è quello oltre il quale un clic diventa un trascinamento, un tocco uno scorrimento e una pressione non vale più.
- Sotto il cursore del doppio clic c'è una riga su cui provarlo: la pagina scrive la parola scelta.

## Gesti in una sola applicazione

Con tre o quattro dita sulla finestra di un'applicazione un gesto può fare altro ([decisione 0213](../decisions/0213-gesti-per-applicazione.md)). In fondo alla pagina si sceglie l'applicazione, poi il gesto e l'operazione. «Come altrove» toglie la scelta.

- Conta la finestra toccata dal primo dito. Sullo sfondo, sulla barra e sul dock valgono i gesti di tutti.
- Nella preferenza c'è una riga per ogni scelta, per esempio `gesto-in = rustyphotos swipe:3:su nessuna`, con l'identificativo dell'applicazione.
- Con «Solo gesti semplici» non vale nessuna di queste scelte.

Se il servizio dei gesti si interrompe, il servizio grafico gli consegna di nuovo le scelte alla ripartenza.

## Tornare indietro

- Scegliere un profilo toglie le modifiche fatte a mano.
- **Ctrl+Alt+Esc** riporta al profilo Standard fino alla fine della sessione, anche se una finestra non risponde. Le scelte salvate restano.
- Ogni operazione assegnabile a un gesto si raggiunge anche con il mouse o con la tastiera.

## Prove

Su Linux: formato, valori errati, modifiche tutte o nessuna, pagina con ogni profilo e con il testo grande, ricerca.

In QEMU, scenario `scorciatoie`:

- `mario` prova una combinazione già in uso, poi ne sceglie una libera per le Applicazioni: la nuova funziona subito, la precedente non fa più nulla;
- `anna` trova quelle iniziali e toglie la scorciatoia delle Impostazioni, che sparisce dal menu dell'utente;
- dopo lo spegnimento, sul disco c'è soltanto ciò che ognuno ha cambiato.

In QEMU, scenario `gesti`, con uno schermo tattile virtuale:

- `mario` assegna le Applicazioni a tre dita verso l'alto e il gesto apre subito il launcher;
- `mario` salva un profilo, ne prova un altro e torna al proprio dopo aver letto le differenze; `anna` non lo trova;
- `mario` dimezza la velocità del puntatore, e da lì il mouse simulato percorre il doppio per arrivare agli stessi punti;
- `mario` allunga il tempo del doppio clic a 1,45 secondi: due clic a un secondo di distanza scelgono una parola nella riga di prova, mentre con il tempo iniziale non lo farebbero;
- `mario` sceglie che il doppio clic sul titolo riduca la finestra a icona, e lo prova su quella delle Impostazioni;
- `mario` assegna le Applicazioni e le Notifiche ai due gradi della pressione. Tenendo premuto il dock e rilasciando al primo apre il launcher, arrivando al secondo le notifiche. Esc annulla la pressione;
- `anna` non trova le scelte di `mario`: per lei lo stesso gesto non fa nulla, finché non gli assegna le notifiche;
- `anna` assegna le Applicazioni allo stesso gesto nelle sole Impostazioni: sulla loro finestra apre il launcher, sullo sfondo le notifiche;
- con Ctrl+Alt+Esc il gesto di `anna` torna senza effetto, sullo sfondo e sulla finestra;
- dopo lo spegnimento, sul disco ci sono le scelte di ciascuno.

**Servono dispositivi fisici** per giudicare comodità, tempi e soglie, e per il touchpad, che QEMU non offre.

## Limiti attuali

- Dei clic si riassegnano quelli sul titolo delle finestre ([decisione 0175](../decisions/0175-clic-sul-titolo.md)): quelli dentro un'applicazione appartengono a lei. La pressione prolungata si assegna solo per dock e barra ([decisioni 0179](../decisions/0179-pressione-prolungata.md) e [0202](../decisions/0202-gradi-della-pressione.md)).
- Una scorciatoia si sceglie da un campo, non premendola: quelle del sistema non arrivano alle applicazioni.
- L'area di prova riguarda solo il doppio clic. Il nome di un profilo salvato si cambia solo con RustyFiles.
