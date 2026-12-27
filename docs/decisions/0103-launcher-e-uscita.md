# 0103 — Launcher, applicazioni preferite e uscita

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 e le sue precisazioni
- **Riferimenti:** specifica, Fase 13; REV8; decisioni [0101](0101-preferenze-dell-utente.md) e [0102](0102-barra-dock-e-ripartenza.md)

## Contesto

Con la barra e il dock si usano le applicazioni installate, ma non si possono cercare, né scegliere quali tenere nel dock, né riavviare o spegnere il computer.

## Decisione

Il launcher è un menu della scrivania, aperto dalla barra, dal dock o con Sistema+Spazio.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Dock | Launcher, preferite, poi le altre applicazioni aperte | Con molte applicazioni installate il dock della tappa precedente non basterebbe |
| All'inizio | Nessuna preferita | Non esistono ancora applicazioni del sistema da proporre |
| Ricerca | Nome e descrizione, sul computer, senza un indice | Bastano poche decine di applicazioni, e nulla esce dal computer |
| Preferite e recenti | In un file a parte del servizio delle preferenze | Non riguardano l'aspetto, e raccontano le abitudini di una persona |
| Recenti | Attive, con un comando per dimenticarle | Un interruttore arriva con RustySettings |
| Uscita con applicazioni aperte | La scrivania chiede loro di chiudersi; dopo 5 secondi decide l'utente | Un'applicazione bloccata non deve trattenere nessuno, e una con modifiche non salvate non deve perderle senza avviso |
| Riavvio e spegnimento | La scrivania finisce con un codice, che la sessione trasmette al programma iniziale | Nessun nuovo diritto alla scrivania: chi usa il computer può già uscire |
| Categorie | Assenti | I pacchetti non le dichiarano; aggiungerle cambia il formato, e va deciso a parte |

## Alternative scartate

- **Un programma separato per il launcher.** Dovrebbe conoscere le stesse applicazioni e finestre, e si aprirebbe più lentamente.
- **Chiudere subito tutto all'uscita.** Farebbe perdere il lavoro non salvato.
- **Un canale della scrivania verso il programma iniziale per spegnere.** Un codice alla fine basta, e non resta disponibile durante l'uso.

## Conseguenze

- Qualsiasi utente, anche un ospite, può riavviare e spegnere.
- L'attesa di 5 secondi vale per tutte le applicazioni insieme.
- L'avvio di un'applicazione non ferma più la scrivania mentre se ne controlla la firma.

## Verifica

Prove di `nova-desktop`, `nova-preferences`, `nova-ui-core` e `nova-window-manager` su Linux; scenario `launcher`. Il dettaglio è in [Scrivania](../apps/scrivania.md#prove).
