# 0231 — Finestre dei programmi per Linux

- **Stato:** Presa durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, cap. sulla compatibilità; roadmap, Fase 14B; decisioni [0067](0067-programmi-linux.md), [0074](0074-applicazioni-linux.md) e [0229](0229-servo-in-nova-os.md)

## Contesto

I programmi per Linux funzionavano solo da riga di comando. Quelli con finestre parlano con il servizio grafico attraverso un protocollo: quello attuale è Wayland, il precedente è X11. Lo stesso passaggio serve alla proposta per portare Servo in NOVA Browser.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Protocollo | Wayland, con le parti che i programmi richiedono per partire: superfici, memoria condivisa, finestre e menu `xdg-shell`, puntatore, tastiera e tocco | Lo usano GTK, Qt, SDL e i programmi in Rust. È piccolo e descritto da documenti pubblici |
| Dove si traduce | Nel processo del programma, in `compat/nova-linux-wayland` | Non serve un servizio in comune tra programmi. Il servizio grafico vede una finestra qualsiasi e non cambia |
| Privilegi | Nessuno in più: gli stessi di un'applicazione di NOVA OS | Il programma non può leggere lo schermo, i tasti o le finestre degli altri |
| Chi può aprirle | Le applicazioni con `finestre = sì` nel manifesto | Si vede prima di installare, e la scrivania sa quali mostrare |
| Memoria condivisa | Solo `memfd_create`. Il traduttore copia l'immagine quando il programma la consegna | Il processo è uno solo: bastano gli stessi indirizzi, senza una funzione nuova del kernel. L'immagine torna subito al programma |
| Cornice | La disegna NOVA OS | Le finestre hanno tutte gli stessi pulsanti. Se il programma ne disegna una propria, resta all'interno |
| Menu | Dentro la finestra | Il servizio grafico non ha ancora finestre legate a un'altra |
| Tastiera | Il carattere lo decide NOVA OS. Il programma riceve una tastiera americana, più un tasto inesistente per ogni altro carattere | Funzionano la disposizione scelta dall'utente e i tasti morti, e le scorciatoie restano quelle previste dal programma |
| Memoria | 128 MiB invece di 64, più quella per le immagini | È un limite: si occupa solo ciò che serve. `python3` e `curl` insieme lo superavano, e un programma con GTK ne usa di più |
| Appunti | Solo testi, con le regole delle altre applicazioni: senza permesso il programma legge ciò che l'utente incolla con Ctrl+V. Al programma si offre sempre un testo, anche se gli appunti sono vuoti | Il programma non deve sapere che cosa c'è negli appunti prima che l'utente voglia incollarlo |
| Tocco | Chi non lo conosce riceve i movimenti del puntatore | Altrimenti la finestra non risponderebbe al dito |

## Alternative

- **X11.** Molto più grande, e permette a ogni programma di leggere i tasti degli altri. I programmi che conoscono solo X11 restano esclusi.
- **Una libreria pronta, come `smithay` o `wayland-server`.** Richiede la libreria standard, prese e descrittori di Linux: qui il traduttore è `no_std`.
- **Un programma separato che fa da servizio Wayland.** Richiederebbe di condividere la memoria tra processi per ogni immagine, e un canale in più da proteggere.

## Conseguenze

- Un programma che calcola a lungo senza chiamare il sistema non risponde alla finestra, come accade su Linux.
- «Incolla» scelto da un menu del programma non funziona senza il permesso di leggere gli appunti: vale solo Ctrl+V.
- Un testo copiato si ritira subito e per intero, fino a 1 MiB. Le immagini e i testi con formattazione restano dentro il programma.
- Il trascinamento dentro la stessa finestra è arrivato con la [decisione 0281](0281-trascinamento-nei-programmi-linux.md). Mancano quello tra finestre, l'accelerazione grafica, le immagini del puntatore disegnate dal programma e il blocco del puntatore per i giochi.
- Un processo avviato dal programma non può aprire finestre: la presa resta a chi l'ha aperta.
- Le richieste possono essere ostili. Una prova ne invia a caso a mille connessioni: una sbagliata chiude solo la propria.
