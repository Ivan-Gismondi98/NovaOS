# 0255 — Anteprime delle finestre dal dock

- **Stato:** Approvata la prima tappa; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, con il piano, il 28 dicembre 2026. La seconda tappa richiede un'altra approvazione
- **Riferimenti:** [panoramica](0133-panoramica.md), [ingrandimento del dock](0254-ingrandimento-del-dock.md), [barra e dock](0102-barra-dock-e-ripartenza.md)

## Contesto

Il dock indicava le applicazioni aperte, ma non le loro finestre. Per riconoscerne una servivano il menu Finestre o la panoramica, che copre tutto lo schermo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando compare | Dopo mezzo secondo con il mouse sulla stessa icona | Chi attraversa il dock vede solo i nomi |
| Da un'icona all'altra | Con il pannello aperto si passa subito, senza attendere | L'attenzione è già sulle anteprime |
| Quando si chiude | 0,3 secondi dopo che il mouse ha lasciato sia l'icona sia il pannello | È il tempo per attraversare lo spazio che li separa |
| Che cosa contiene | Un'anteprima con il titolo per ogni finestra dell'applicazione, anche ridotta a icona o in un altro desktop, e in quel caso lo scrive | Il dock raggiunge già quelle finestre |
| Ordine | Quello di apertura | Le anteprime non cambiano posto quando si usa una finestra |
| Quante | Sei, o quelle che entrano nella larghezza dello schermo: le ultime usate. Delle altre si indica il numero | Più piccole non si riconoscerebbero |
| Clic su un'anteprima | Porta davanti la finestra, e mostra il suo desktop | Come dal dock e dal menu |
| Clic sull'icona | Funziona come prima. Il pannello si chiude e non torna finché non si indica un'altra icona | Non deve coprire la finestra appena scelta |
| Dita, tastiera, menu aperti, Edit Mode | Nessun pannello | Un dito copre l'icona; la tastiera ha la panoramica e Alt+Tab |
| Chi disegna le anteprime | Il servizio grafico, come nella panoramica | Il contenuto delle finestre non arriva alla scrivania |

## Una superficie nuova

La panoramica copre le finestre e prende la tastiera. Qui non deve accadere: chi sta scrivendo continua a farlo mentre guarda le anteprime. `Place::Previews` e `Place::PreviewsAbove` ricevono i clic, non prendono la tastiera quando compaiono e lasciano visibili le finestre. Le può aprire solo la scrivania, e `ShowPreviews` vale solo per queste e per la panoramica.

## Costo

Un'anteprima è la media dei punti che rappresenta. Su uno schermo denso se ne leggevano sedici per ogni pixel, cioè sessantaquattro per ogni punto al 200%. Ora il numero dipende dall'ingrandimento e la qualità, a parità di dimensioni, resta quella di uno schermo normale. Vale anche per la panoramica.

Tempo mediano per immagine del servizio grafico, su Linux nel contenitore di sviluppo, con uno schermo 3840×2160 al 200% e finestre di 3200×1800 pixel:

| Anteprime | Pannello ridisegnato per intero | Finestra che cambia per intero sotto al pannello |
|---|---|---|
| Nessuna | 7,4 ms | 21,1 ms |
| Una | 8,8 ms | 22,5 ms |
| Due | 10,1 ms | 23,9 ms |
| Sei | 16,3 ms | 29,5 ms |

A 60 immagini al secondo il limite è 16,7 ms. Il pannello, misurato sempre con la larghezza di sei anteprime, si ridisegna per intero solo mentre compare o scompare, per 200 ms: con sei finestre così grandi è al limite. Una finestra che cambia per intero lo superava già senza anteprime.

Su GhismoPC, il 28 dicembre 2026 in 4K:

| Anteprime | Tempo per immagine |
|---|---|
| Una | 6,3 ms |
| Due | 13,5 ms |
| Sei grandi insieme | Tipico 19,5 ms, massimo 31,2 ms |

Con sei anteprime grandi il limite era superato: qualche immagine si perdeva. Il Señor ha provato le anteprime su quel computer, in una macchina virtuale, e le ha confermate.

### Anteprime conservate

Dal 29 dicembre 2026 il servizio grafico conserva i pixel delle anteprime visibili. Prima, mentre il pannello compariva, ogni immagine rileggeva da capo tutte le finestre.

- Di un'anteprima si ricalcolano solo le righe in cui la finestra è cambiata.
- Alla prima immagine il pannello è ancora invisibile: quel tempo serve a calcolare le anteprime.
- La dissolvenza di pannelli e anteprime si applica in un passaggio solo.
- Tutte insieme occupano al massimo 16 MiB: le altre si calcolano ogni volta, come prima. Quando il pannello si chiude non resta nulla.

Vale anche per la panoramica. Stessa prova nel contenitore di sviluppo, con il pannello che compare in 4K al 200% davanti a finestre di 3200×1800 pixel. I tempi non si confrontano con quelli delle tabelle precedenti, presi in un altro momento e con un pannello diverso:

| Anteprime | Prima: tipico | Prima: massimo | Ora: tipico | Ora: massimo |
|---|---|---|---|---|
| Una | 18 ms | 19,5 ms | 10,6 ms | 11,1 ms |
| Sei | 33 ms | 34,2 ms | 13,2 ms | 15,8 ms |

Ogni immagine della comparsa ha gli stessi punti di prima.

La stessa misura su GhismoPC, il 29 dicembre 2026, in Ubuntu fuori da QEMU, in 4K al 200%. «Prima» è il programma del 28 dicembre eseguito di nuovo lo stesso giorno:

| Il pannello compare con | Prima: tipico | Prima: massimo | Ora: tipico | Ora: massimo |
|---|---|---|---|---|
| Una anteprima | 3,5 ms | 4,7 ms | 2,3 ms | 4,0 ms |
| Due | 6,5 ms | 7,7 ms | 4,0 ms | 4,8 ms |
| Sei | 19,3 ms | 20,9 ms | 11,7 ms | 13,5 ms |

Nessuna delle 600 immagini supera i 16,7 ms. **Resta oltre il limite un solo caso:** sei anteprime grandi aperte mentre una finestra cambia per intero. Richiede 17,0 ms di solito e 28,0 al massimo, contro 19,8 e 21,8 di prima; 381 immagini su 400 superano il limite.

## Alternative

- **Mostrare il pannello solo con due o più finestre.** Più discreto, ma non si vedrebbe che cosa contiene una finestra ridotta a icona.
- **Solo le finestre del desktop visibile.** Il dock porterebbe però a finestre che il pannello non mostra.
- **Un interruttore nelle Impostazioni.** Si può aggiungere.

## Conseguenze

- Chi guarda lo schermo può vedere il contenuto di una finestra ridotta a icona, come già nella panoramica.
- Se la scrivania si interrompe, il pannello sparisce con lei e le finestre continuano.
- Non si chiude con la tastiera: basta spostare il mouse o premere l'icona.

## Seconda tappa

Un pulsante per chiudere una finestra dalla sua anteprima, e il pannello aperto dalla tastiera quando il dock ha il focus: [decisione 0269](0269-anteprime-chiuse-e-dalla-tastiera.md).

## Verifica

Su Linux, prove di `nova-desktop` (attese, passaggio tra icona e pannello, più finestre, finestre nascoste, clic, dito, tastiera, menu) e di `nova-window-manager` (posto, clic, tastiera, diritti). In QEMU gli scenari `anteprime` (in basso e a sinistra) e `impostazioni` (a sinistra) confrontano ogni punto dello schermo.
