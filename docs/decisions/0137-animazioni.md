# 0137 — Animazioni della scrivania

- **Stato:** Piano approvato; dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0050](0050-finestre.md), [0101](0101-preferenze-dell-utente.md) e [0105](0105-trasparenza-delle-superfici.md); [Design System](../design/NOVA_DESIGN_SYSTEM.md#animazioni)

## Contesto

Il piano della tappa 13.9 prevede animazioni riducibili. L'utente può già scegliere "Complete", "Ridotte" o "Spente", ma non c'era nulla da animare.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si anima | La comparsa di finestre, menu, notifiche e pannelli, anche quando si cambia desktop o si sblocca lo schermo | È il momento in cui un movimento aiuta a capire da dove arriva qualcosa |
| Come | Dissolvenza, salendo di 12 punti | Discreta, e uguale ovunque |
| Quanto dura | 280 ms per le finestre, 200 per il resto, come nel Design System | Durate già proposte |
| Movimento ridotto | Solo la dissolvenza, al massimo 120 ms | Chi soffre il movimento non deve vederne |
| Animazioni spente | Tutto compare subito | È ciò che si è chiesto |
| Ciò che si chiude | Sparisce subito. *Sostituita dalla decisione [0155](0155-animazioni-di-chiusura.md)* | Tenerne l'immagine richiede memoria di un programma che può non esserci più |
| Blocco dello schermo | Le finestre spariscono subito, e solo dopo compare la schermata di accesso | Il contenuto non deve restare visibile nemmeno per un istante |
| Chi le disegna | Il servizio grafico, senza chiedere nulla ai programmi | Un'applicazione lenta non le rallenta |
| Chi legge lo schermo | Trova ogni cosa già al suo posto | Un'immagine a metà non serve a nessuno |
| Computer lento | Conta il tempo trascorso, non il numero di immagini | Dura sempre uguale, con meno passaggi |

Tasti e clic funzionano da subito: un'animazione non fa attendere chi la usa.

## Alternative scartate

- **Spegnerle da sole sui computer lenti,** come la trasparenza. Durano poco e riguardano una zona alla volta. Da rivedere con le misure su un computer reale.
- **Far scorrere i desktop di lato.** Più chiaro, ma va ridisegnato tutto lo schermo a ogni immagine.

## Conseguenze

- Per meno di un terzo di secondo una finestra nuova richiede più lavoro: tutta la sua zona si ridisegna a ogni immagine.
- Gli scenari in QEMU attendono la fine delle animazioni, e verificano l'immagine finale. I passaggi intermedi sono provati su Linux.
