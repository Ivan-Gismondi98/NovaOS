# 0281 — Trascinamento dentro i programmi per Linux

- **Stato:** Sviluppata con la delega del 29 dicembre 2026, da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, con la delega ad accettare le scelte consigliate
- **Riferimenti:** [finestre dei programmi per Linux](0231-finestre-dei-programmi-linux.md), [trascinare dalle finestre](0267-trascinare-dalle-finestre.md)

## Contesto

Nei programmi per Linux con finestre non si poteva trascinare nulla: né un testo selezionato, né una scheda, né un elemento di un elenco. La richiesta del programma veniva ignorata.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove arriva | Nella finestra in cui è cominciato, compresi i suoi menu | Copre testo, schede ed elenchi. Uno scambio tra applicazioni diverse richiede una funzione nuova del servizio grafico, con i propri permessi |
| Chi vede i dati | Solo il programma: li scrive in un flusso che riapre verso sé stesso | NOVA OS non li legge e non li conserva, e nessun'altra applicazione li riceve |
| Quando comincia | Solo mentre l'utente preme un pulsante o tocca lo schermo | Un programma non può trattenere il puntatore da sé |
| Immagine | Segue il puntatore, dentro la finestra | La disegna il programma. Fuori dalla finestra potrebbe imitare altre parti dello schermo |
| Copia o spostamento | Ctrl copia, Maiusc sposta, altrimenti sceglie chi riceve | È il comportamento comune su Linux |
| Annullare | Esc, oppure rilasciare dove nessuno accetta. Il puntatore mostra un divieto | L'utente sa prima di rilasciare che non succederà nulla |

## Conseguenze

- Una scheda portata fuori dalla finestra torna al suo posto: non diventa una finestra nuova.
- Non si trascina tra due finestre, nemmeno dello stesso programma, né tra un programma per Linux e un'applicazione di NOVA OS, per esempio un file da RustyFiles. Restano da fare.
- Servizio grafico, kernel e permessi non cambiano.

## Verifica

- Su Linux: passaggio dei dati, rifiuto, Esc, finestra chiusa durante il trascinamento, dito, programmi con la versione precedente del protocollo, e mille connessioni con richieste a caso.
- Con GTK 3 vero, collegato al traduttore su Linux: testo trascinato tra due campi, scheda spostata, scheda lasciata fuori dalla finestra.
- In QEMU, scenario `linux-finestre`: testo trascinato con il mouse e con il dito, lasciato, rifiutato e annullato, confrontato pixel per pixel.
