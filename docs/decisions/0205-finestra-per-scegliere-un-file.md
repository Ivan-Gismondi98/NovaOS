# 0205 — Finestra di sistema per scegliere un file

- **Stato:** Finestra approvata, dettagli da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Il responsabile del progetto, 27 dicembre 2026: una finestra di sistema che serva a tutte le applicazioni. I dettagli sono dell'autore
- **Riferimenti:** Specifica, cap. 0.1; decisioni [0019](0019-servizio-dei-file.md) e [0140](0140-pagina-dei-suoni.md), che completa

## Contesto

Un'applicazione che ha bisogno di un file dell'utente poteva solo chiedere il permesso di leggere tutti i documenti. Per questo le Impostazioni non permettevano di sostituire un suono, anche se il servizio dei suoni lo prevede.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi mostra la finestra | Un programma a parte, `/programmi/scelta-file`, avviato dal gestore delle applicazioni | L'applicazione non vede cartelle, nomi e ricerche |
| Che cosa riceve l'applicazione | Una copia del file scelto e il suo nome | Non sa in quale cartella si trovi e non può modificarlo |
| Consenso | La scelta stessa. Nessun permesso da concedere prima | Una domanda in più non aggiungerebbe informazioni |
| Nome di chi chiede | Lo scrive il gestore, in alto nella finestra | Un'applicazione non può presentarsi come un'altra |
| Diritti della finestra | Documenti in sola lettura e dischi esterni. Niente rete, audio o preferenze | Bastano per scegliere |
| Quante insieme | Una | Si sa sempre a chi si consegna il file |
| Grandezza | Fino a 64 MiB, meno se l'applicazione lo chiede | Il file passa dalla memoria |
| Se l'applicazione finisce prima | La finestra si chiude da sola | Nessuno aspetta più il file |

La richiesta passa dall'ingresso con cui un'applicazione apre le finestre (`Door::choose_file`): chi non ha finestre non può chiedere nulla. Il gestore apre un canale diretto tra i due programmi e non vede né la richiesta né il file.

## Alternative scartate

- **Una finestra disegnata da ogni applicazione**: servirebbe il permesso su tutti i documenti.
- **Consegnare il file aperto**: un canale verso il servizio dei file dà più di una copia, e il file potrebbe cambiare durante la lettura.
- **Nuova cartella concessa all'applicazione**: utile a un programma che lavora su molti file. Si potrà aggiungere.

## Conseguenze

- La pagina Suoni permette di usare un proprio file WAV per ogni evento e di tornare all'originale.
- Le applicazioni insieme scendono da 25 a 24: il gestore attende al massimo 64 oggetti, e la finestra ne occupa due.
- La finestra riusa l'elenco e la ricerca di RustyFiles.

## Limiti

- Si sceglie un file da leggere. Per salvarne uno vale la decisione [0206](0206-salvare-dove-vuole-l-utente.md).
- Un disco esterno resta scrivibile per la finestra, che non lo modifica: il servizio dei dischi non ha ancora una sola lettura.
- Un suono deve essere un WAV stereo a 16 bit e 48 000 campioni al secondo, lungo al massimo 10 secondi. Gli altri vengono rifiutati con un messaggio, non convertiti.

## Verifica

Su Linux: richiesta e risposta, nomi e misure errati, elenco filtrato, ricerca, doppio clic, file troppo grande, rinuncia, suono sostituito e ripristinato. In QEMU, scenario `scelta-file`: `mario` sceglie prima un file rovinato, che viene rifiutato, poi uno buono, che si ascolta e finisce per intero nella registrazione della scheda audio. I suoi documenti restano identici. `anna` rinuncia, poi spegne il computer con la finestra aperta.
