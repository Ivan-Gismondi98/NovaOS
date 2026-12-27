# 0155 — Animazioni di chiusura e del cambio di desktop

- **Stato:** Piano approvato; dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** completa la decisione [0137](0137-animazioni.md), di cui sostituisce la riga «Ciò che si chiude»

## Contesto

Finestre e menu comparivano gradualmente ma sparivano di colpo. La memoria di una finestra chiusa torna subito al programma, che può non esserci più: per disegnarla ancora andrebbe trattenuta.

## Decisione

Il servizio grafico **conserva la zona dello schermo com'era un istante prima della chiusura** e la dissolve sopra a ciò che resta. Non trattiene la memoria di nessun programma.

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si dissolve | Finestre, menu, notifiche, suggerimenti e anteprime che si chiudono, e tutto il desktop quando si passa a un altro | Una sola regola: ciò che non c'è più |
| Quanto dura | 120 ms, con la curva di uscita del Design System | Chi chiude ha già finito: non deve aspettare |
| Movimento ridotto | Uguale: è già solo una dissolvenza | Nulla si sposta |
| Animazioni spente | Sparisce tutto subito | È ciò che si è chiesto |
| Blocco dello schermo | Sparisce tutto subito, compreso ciò che si stava chiudendo | Il contenuto non deve restare visibile nemmeno per un istante |
| Chi legge lo schermo | Non trova più ciò che si è chiuso | L'immagine è già quella finale |
| Memoria insufficiente | Sparisce tutto subito | Un'animazione non vale un errore |

## Conseguenze

- Serve per 120 ms una copia della zona: al massimo quella di uno schermo intero.
- Se nella stessa zona intanto qualcosa si sposta, per un istante se ne intravede la posizione precedente.
- Cambiare desktop ridisegna tutto lo schermo a ogni immagine. In 4K la fluidità va misurata su un computer reale.

## Verifica

Su Linux: passaggi intermedi, arrivo all'immagine finale, blocco durante una chiusura, animazioni spente. In QEMU gli scenari della scrivania verificano l'immagine finale.
