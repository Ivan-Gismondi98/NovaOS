# 0385 — Trascinamento tra applicazioni diverse

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** proposta durante il lavoro notturno delegato il 30 dicembre 2026
- **Riferimenti:** Fasi 12 e 14B della roadmap; decisioni [0267](0267-trascinare-dalle-finestre.md), [0281](0281-trascinamento-nei-programmi-linux.md) e [0321](0321-scegliere-un-file-nei-programmi-linux.md)

## Contesto

Un programma per Linux poteva trascinare un testo soltanto dentro la propria finestra, e RustyFiles soltanto nel dock e nel Cestino. Portare un testo in un campo di ricerca, o una lettera in un editor, richiede che due programmi isolati si scambino qualcosa. Il rischio è che un programma legga ciò che l'utente gli fa soltanto passare sopra.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Durante il passaggio | La finestra sotto conosce soltanto il genere, testo o documenti, e la posizione. Risponde se lo accetta in quel punto | Attraversare una finestra non le rivela nulla |
| Consegna | Il servizio grafico chiede il contenuto a chi parte solo dopo il rilascio, e solo se la finestra ha accettato | Prima del rilascio il contenuto non lascia il programma di partenza |
| Lettura | Una volta sola, e solo dalla finestra che lo riceve | Non diventa un secondo posto degli appunti |
| Annullamento | Esc, blocco dello schermo, chiusura di una delle due finestre o fine di uno dei due programmi | In questi casi non arriva nulla, nemmeno in ritardo |
| Effetto | Sempre una copia | Nessun programma può togliere qualcosa a un altro |
| Dopo il rilascio | La finestra che riceve diventa quella in uso | È quella su cui l'utente sta lavorando |
| Password | Non si trascinano | Restano nel campo in cui sono scritte |
| Documenti | RustyFiles consegna i percorsi dentro la cartella dei documenti. Il programma per Linux li riceve solo se ha **già** il permesso di leggere i documenti | Trascinare non concede permessi |
| Dischi esterni | I loro elementi vanno solo sul Cestino | I programmi per Linux non vedono quei dischi |
| Contenuti particolari di Linux | Immagini, formattazione e schede passano solo tra finestre dello stesso programma | Il loro formato è noto solo a quel programma |
| Dimensione | Al massimo 1 MiB, come per gli appunti | Un programma non può occupare la memoria del servizio grafico |

Un testo si trascina da e verso i campi di testo delle applicazioni di NOVA OS e i programmi per Linux con finestre. Dentro lo stesso campo un testo si sposta; in un altro si copia.

## Alternative

- **Consegnare il contenuto quando il puntatore entra nella finestra,** come permette Wayland: il programma potrebbe adattare meglio la risposta, ma leggerebbe ciò che gli passa soltanto sopra.
- **Concedere al programma il solo documento trascinato:** il gesto indica bene la volontà dell'utente. Richiede un permesso per singolo file, che il servizio dei file non ha ancora. È il miglioramento da valutare per primo.
- **Passare dagli appunti:** più semplice, ma cancellerebbe ciò che l'utente vi ha copiato.

## Conseguenze

- Un programma per Linux senza il permesso di leggere i documenti rifiuta quelli trascinati, e il puntatore lo mostra.
- Da un programma per Linux non si trascinano file verso NOVA OS.
- NOVA Browser non riceve ancora nulla nelle pagine.
- Dai campi di NOVA OS il testo si trascina con il mouse, non con il dito, che continua a scorrere.
- Una cartella sola va nel dock o nel Cestino, non in un programma.

## Verifica

Scenario `trascinamento` e prove su Linux: vedere [Finestre](../display/finestre.md#da-una-finestra-allaltra). Mai provato su un computer fisico.
