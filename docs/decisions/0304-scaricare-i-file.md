# 0304 — Scaricare i file dai siti

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di colmare le lacune del browser
- **Riferimenti:** specifica, cap. 22; decisioni [0206](0206-salvare-dove-vuole-l-utente.md), [0238](0238-siti-veri.md) e [0300](0300-schede-e-impostazioni-del-browser.md)

## Contesto

Un documento o un archivio offerto da un sito si apriva come una pagina illeggibile, e non si poteva salvare. Servo non prevede di scaricare file.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando è un file | Lo dice il sito (`Content-Disposition`), o il motore non saprebbe mostrarlo, come un PDF o uno ZIP | È la regola degli altri browser |
| Prima di scaricarlo | Il browser mostra sito, nome e grandezza, e chiede. Il motore non legge nulla prima del sì | Un sito può proporre file che nessuno ha chiesto |
| Dove si salva | Lo sceglie ogni volta l'utente, nella finestra di sistema | Il browser continua a non vedere documenti e cartelle, e non serve un permesso nuovo |
| Chi scrive | La finestra di sistema, a file completo | Un file a metà non compare tra i documenti |
| Nome | Quello del sito, senza cartelle, punti iniziali e caratteri invisibili | Un sito può scrivere qualunque cosa, anche fingere un'altra estensione |
| Grandezza | Fino a 64 MB | Il file passa dalla memoria: è il limite della finestra di sistema |
| Quanti insieme | Uno | Si sa sempre che cosa si sta salvando |
| File rifiutato | Per 10 secondi quel sito non può proporne altri | Non può insistere senza lasciare il tempo di chiudere la scheda |

La pagina di prima resta aperta. Una scheda nata solo per il file si chiude da sola.

## Conseguenze

- Il motore isolato consegna al browser anche il contenuto dei file, che il browser non apre e non interpreta.
- `servo-net` ha una modifica in più: consegna il contenuto e risponde alla pagina che non è cambiato nulla.
- Chiudendo una scheda aperta da una pagina si torna ora a quella pagina, non alla scheda accanto.

## Limiti

- L'attributo `download` di un collegamento e i file preparati da una pagina con JavaScript (`blob:`) non si scaricano.
- Chiudendo la finestra lo scaricamento si perde. Non si può sospendere e riprendere.
- Nulla controlla se il file è dannoso.
- I PDF si salvano, ma il sistema non ha ancora un programma che li mostri.

## Alternative

- **Una cartella Scaricati, senza chiedere:** più comoda, ma dà al browser un posto in cui ogni sito può lasciare file. Si può aggiungere come scelta.
- **Scrivere mentre arriva:** toglie il limite dei 64 MB, ma richiede un modo nuovo di consegnare i file alla finestra di sistema.
