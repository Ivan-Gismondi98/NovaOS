# 0212 — RustyPhotos, la finestra che mostra le immagini

- **Stato:** Applicazione approvata; le scelte qui sotto sono state prese durante la delega della notte del 27 dicembre e restano da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0106](0106-rustyfiles.md), [0139](0139-anteprime-delle-immagini.md), [0176](0176-rustyshot.md) e [0210](0210-memoria-delle-applicazioni.md)

## Contesto

RustyFiles mostrava solo una piccola anteprima delle immagini, e nessuna applicazione apriva un file. La 0139 aveva lasciato aperta la possibilità di leggere le immagini in un programma separato, perché un'immagine può venire da chiunque ed essere costruita per sfruttare un difetto.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove sta | Un'applicazione a sé, RustyPhotos. Nome provvisorio | Chi legge l'immagine non deve poter cambiare i documenti |
| Che cosa vede | La sola cartella dell'immagine, in sola lettura, con ciò che contiene | Serve per passare alla precedente e alla successiva. Gli altri documenti restano fuori |
| Come si apre | Dal secondo clic o da «Apri» in RustyFiles. Dal menu mostra l'ultima immagine salvata in Documenti, cartella Immagini | Lì mette le sue anche RustyShot |
| Chi può chiederlo | Solo RustyFiles, indicando un file dentro ai documenti. Il gestore delle applicazioni controlla che esista e consegna la cartella | RustyFiles non può concedere più di ciò che vede |
| Quante | Una finestra per ogni immagine aperta | Se ne possono confrontare due |
| Memoria | Al massimo 6 milioni di pixel, 24 MB. Una foto più grande si riduce mentre si legge | Con 1 GB di memoria devono convivere più applicazioni |
| Ingrandimento | Da quello che fa entrare tutta l'immagine fino all'800% dei pixel in memoria. Una piccola non viene ingrandita da sola | Un'icona a tutta finestra sarebbe solo sfocata |
| Rotazione | Vale finché si guarda l'immagine e non cambia il file | L'applicazione non può scrivere |

La lettura delle immagini passa da RustyFiles alla libreria `nova-pictures`, usata da entrambi. I limiti sono quelli della 0139.

## Alternative

- **Una vista grande dentro a RustyFiles.** Più semplice, ma ogni immagine verrebbe letta per intero dal programma che può cambiare tutti i documenti.
- **Consegnare solo il file.** È il minimo, ma per passare alla successiva servirebbe ogni volta una nuova richiesta a RustyFiles, che potrebbe essere chiuso.
- **Un elenco generale di applicazioni per ogni tipo di file.** Servirà con più applicazioni che aprono file. Va deciso a parte, insieme a chi può cambiarlo.

## Conseguenze

- Il protocollo del gestore delle applicazioni ha una richiesta in più, e i suoi messaggi arrivano a 1024 byte per contenere un percorso.
- I componenti hanno immagini che ricevono il puntatore, e le applicazioni possono usare la rotellina.
- Un'immagine su un disco esterno va prima copiata nei Documenti: il disco si può togliere tra un'azione e l'altra solo se nessun altro lo usa.
- L'anteprima e le miniature si leggono ancora dentro a RustyFiles.

## Verifica

Vedi [RustyPhotos](../apps/rustyphotos.md#prove).
