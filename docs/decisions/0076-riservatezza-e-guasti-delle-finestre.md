# 0076 — Riservatezza e guasti delle finestre

- **Stato:** Tappa approvata; dettagli scelti per delega, da rivedere
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 12: tappa 12.7
- **Riferimenti:** specifica, cap. 17; REV8; Fase 12; decisioni [0050](0050-finestre.md), [0062](0062-servizio-grafico.md) e [0075](0075-input-delle-finestre.md)

## Contesto

I permessi `schermo` e `appunti` esistevano, ma nulla li applicava: mancavano la cattura dello schermo e gli appunti. Se si interrompeva il servizio grafico, i programmi perdevano le finestre e non potevano riaverle.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove si applicano i permessi | Nel servizio grafico. Ogni canale ha due diritti, leggere lo schermo e incollare, stabiliti da chi avvia il programma | Il programma non può cambiarli, né ottenere un canale con diritti maggiori |
| Accesso al servizio | Un programma riceve un ingresso, non il canale. All'ingresso risponde chi lo ha avviato, con un canale che ha sempre gli stessi diritti | Dopo un guasto lo stesso ingresso porta al servizio nuovo |
| Dopo un guasto del servizio | Le finestre tornano con titolo e dimensioni. La posizione la sceglie il servizio, e gli appunti sono vuoti | Il servizio non conserva su disco ciò che l'utente vede o copia |
| Memoria | La fornisce sempre chi chiede, per gli appunti come per l'immagine dello schermo | Un programma non consuma quella del servizio |
| Appunti | Testo fino a 1 MiB. Si copia e si incolla solo mentre l'utente usa il programma. Rileggere il proprio testo non richiede permessi | Un programma in secondo piano non deve spiare o sostituire ciò che si copia |
| Fine della sessione | Gli appunti si svuotano | L'utente successivo non deve trovarli |
| Immagine dello schermo | Uno schermo intero, senza puntatore, una per ogni aggiornamento | Chi legge spesso non deve rallentare gli altri |
| Avviso | In alto al centro compare «nome» sta leggendo lo schermo, per almeno 3 secondi, anche se il programma è già finito. Non fa parte dell'immagine letta | L'utente lo deve sapere sempre, e il programma non può coprirlo |
| Scrivania | Riceve un ingresso senza diritti di lettura | Barra e dock non ne hanno bisogno |
| Memoria dei programmi con finestre | 128 MiB invece di 8, meno se non ce n'è abbastanza | Con 8 un'applicazione installata non riusciva a ingrandire la propria finestra |
| Cornici | Conservate compresse, senza perdite | Una finestra larga 8192 pixel ne occupava 20 MB: un programma poteva esaurire la memoria del servizio. Ora ne occupa 0,7 |

## Alternative scartate

- **Conferma a ogni lettura dello schermo.** Va aggiunta quando esisteranno le finestre di dialogo del sistema (Fase 13). Il permesso dura già al massimo una sessione.
- **Servizio che riapre da solo le finestre.** Le immagini appartengono ai programmi, che le devono comunque ridisegnare.
- **Guasti provocati da comandi nascosti nei driver veri.** Il codice di prova non deve trovarsi nel sistema: due driver di prova contengono quelli veri e aggiungono il guasto.

## Conseguenze

- Il servizio grafico può usare 32000 pagine invece di 26000.
- Il gestore delle applicazioni ne tiene aperte al massimo 30 invece di 32: ognuna occupa due posti nella sua attesa, che ne ha 64.
- I programmi scritti prima di questa tappa vanno adattati: ricevono un ingresso al posto del canale.
- Senza schermo il servizio non lavora più senza sosta in attesa del driver.

## Verifica

Prove di protocollo, regole e composizione su Linux; scenari `riservatezza` e `finestre-firmware`.
