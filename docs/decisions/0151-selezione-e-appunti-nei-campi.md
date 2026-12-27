# 0151 — Selezione del testo e appunti nei campi

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0076](0076-riservatezza-e-guasti-delle-finestre.md) e [0100](0100-componenti-nelle-finestre.md)

## Contesto

Nei campi si poteva solo scrivere e cancellare. Il servizio grafico aveva già gli appunti, ma per leggere ciò che ha copiato un'altra applicazione serve il permesso `appunti`. Nessuna applicazione del sistema lo ha, quindi copiare da una finestra all'altra era impossibile.

## Decisione

- In ogni campo si seleziona con mouse e tastiera, e si copia, taglia e incolla con **Ctrl+C, Ctrl+X e Ctrl+V**. Vale per tutte le applicazioni senza che debbano fare nulla.
- **Premere Ctrl+V autorizza quel programma a leggere gli appunti una volta sola.** Il servizio grafico vede il tasto prima del programma, quindi un programma non può fingere di averlo ricevuto. Il permesso `appunti` resta necessario per leggerli in ogni altro momento.
- Una password si può incollare, ma non copiare.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Durata dell'autorizzazione | Una lettura, finché non si preme un altro tasto e la finestra resta in uso | Un programma non può conservarla per dopo |
| Due clic, tre clic | La parola, tutto il testo; entro 400 millesimi di secondo e 4 punti | Abitudine comune |
| Password | Due clic scelgono tutto | Fermarsi agli spazi li rivelerebbe |
| A capo nel testo incollato | Diventano spazi | I campi hanno una riga sola |
| Lunghezza | Al massimo 1024 caratteri incollati in un campo | Nessun campo ne ha bisogno, e un testo enorme fermerebbe la finestra |

## Alternative scartate

- **Dare il permesso `appunti` alle applicazioni del sistema.** Risolverebbe solo per loro, e potrebbero leggere gli appunti in ogni momento.
- **Chiedere il permesso alla prima volta che si incolla.** Una domanda in più per un'azione che l'utente ha appena chiesto.

## Conseguenze

- Una futura voce di menu «Incolla» disegnata da un programma non basta per leggere gli appunti: dovrà disegnarla il sistema, oppure il programma dovrà avere il permesso.
- Con il tocco si sposta il cursore, ma non si seleziona: servono le maniglie, da disegnare.

## Verifica

Su Linux: regole della selezione, clic, trascinamento, appunti, autorizzazione per una sola lettura. In QEMU, scenario `impostazioni`: un testo copiato dalle Impostazioni si incolla nella ricerca del launcher, che non ha il permesso.
