# 0132 — Desktop virtuali

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0050](0050-finestre.md), [0075](0075-input-delle-finestre.md), [0102](0102-barra-dock-e-ripartenza.md) e [0130](0130-gesti-scelti-dall-utente.md)

## Contesto

I profili di gesti prevedono già tasti e movimenti per passare da un desktop all'altro, senza effetto. Il numero di desktop non era deciso.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi li gestisce | Il gestore delle finestre, nel servizio grafico | Continuano a funzionare mentre la scrivania riparte |
| Quanti | Da uno a otto. Se ne apre uno nuovo andando oltre l'ultimo, o dal menu Finestre | Nessun numero da configurare |
| Desktop vuoti | Si chiudono da soli quando si lasciano, e da un desktop vuoto non se ne apre un altro | Non resta nulla da riordinare |
| Che cosa contengono | Le finestre. Barra, dock, sfondo e notifiche sono gli stessi ovunque | È ciò che serve per separare i lavori |
| Più schermi | Cambiano desktop tutti insieme | Una finestra può stare a cavallo di due schermi |
| Una finestra che si apre altrove | Resta nel desktop in cui è stata chiesta, senza prendere la tastiera | Non interrompe chi sta scrivendo |
| Una finestra scelta da dock o menu | Mostra il suo desktop | Si è chiesto di vederla |
| Dove si vede il numero | "Desktop 2 di 3" nella barra, solo quando sono più di uno | Con un desktop solo non dice nulla |
| Chi può spostare le finestre | Solo la scrivania | Un'applicazione non deve sapere delle altre |

Con Ctrl+Sistema e una freccia, o con il gesto del profilo in uso, si passa al desktop accanto. Il menu Finestre elenca le finestre di tutti i desktop e sposta quella in uso.

## Alternative scartate

- **Numero fisso.** La specifica non lo indica, e i riferimenti grafici ne mostrano da due a cinque.
- **Un gruppo di desktop per ogni schermo.** Da riconsiderare quando gli schermi si potranno disporre liberamente.
- **Gestirli nella scrivania.** Se si interrompesse, le finestre nascoste non si raggiungerebbero più.

## Conseguenze

- Una finestra nascosta non riceve eventi e continua a funzionare. Un trascinamento in corso si annulla cambiando desktop.
- Alt+Tab passa solo tra le finestre visibili.
- I desktop non si conservano dopo l'uscita: si ricomincia da uno.
- Nessuna animazione durante il passaggio.
