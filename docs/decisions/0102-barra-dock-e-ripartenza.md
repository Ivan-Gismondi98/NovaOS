# 0102 — Barra, dock e ripartenza della scrivania

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 e le sue precisazioni
- **Riferimenti:** specifica, Fase 13; REV8; REV17; decisioni [0050](0050-finestre.md), [0062](0062-servizio-grafico.md), [0063](0063-gestore-delle-applicazioni.md) e [0101](0101-preferenze-dell-utente.md)

## Contesto

Il responsabile del progetto ha confermato un processo separato dal servizio grafico: se la scrivania si arresta, le finestre devono continuare a funzionare e la scrivania deve poter ripartire.

## Decisione

Barra, dock e menu sono un programma della sessione, `nova-desktop`, senza diritti sul sistema oltre a quelli sulle finestre.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Diritto di scrivania | Lo concede il gestore delle applicazioni a un solo programma | Un'applicazione non può mettersi sopra alle altre, riservare spazio o leggere i titoli altrui |
| Chi la riavvia | Il gestore delle applicazioni, che ha già avviato tutto il resto | Le applicazioni restano sue: non se ne accorgono |
| Attese | 250 ms, raddoppiate a ogni interruzione ravvicinata. Alla settima la sessione finisce | Un difetto passeggero si nota appena, uno permanente non lascia l'utente davanti a uno schermo vuoto |
| Spazio riservato | Resta anche mentre la scrivania manca | Le finestre ingrandite non saltano |
| Clic su barra e dock | La finestra in uso conserva la tastiera; i menu la prendono e poi la rendono | Si può guardare l'elenco delle finestre senza perdere il punto in cui si scriveva |
| Clic nel dock | Avvia, porta davanti oppure passa alla finestra successiva della stessa applicazione | Un solo gesto per tutti i casi |
| Tastiera | Sistema+B per la barra, Sistema+T per il dock. Si possono cambiare | Libere nei quattro profili, e ricordano il nome |
| Icone | Una generica con la prima lettera del nome | I pacchetti non contengono ancora un'icona |
| Orologio | L'ora del computer, senza fuso orario | Come per l'[aspetto automatico](0101-preferenze-dell-utente.md): il fuso orario non esiste ancora |
| Dock vuoto | Non compare e non occupa spazio | Senza applicazioni non serve |

## Alternative scartate

- **Barra e dock nel servizio grafico.** Un loro difetto chiuderebbe tutte le finestre.
- **Superfici normali, tenute davanti con una richiesta.** Qualsiasi applicazione potrebbe usarla per imitare il sistema.
- **Riavvio affidato al programma iniziale.** Dovrebbe riaprire l'intera sessione, e con essa le applicazioni.

## Conseguenze

- La scrivania legge i titoli di tutte le finestre, ma non il loro contenuto.
- Un'applicazione senza finestre resta nel dock come aperta. Per ora non si può chiudere da lì.
- Un canale del kernel ha un solo proprietario e non si duplica: il gestore delle applicazioni conserva quelli della scrivania e ne inoltra i messaggi, così può riavviarla.
- Mentre controlla la firma di un'applicazione da avviare, la scrivania attende.

## Verifica

Prove di `nova-desktop`, `nova-window-manager`, `nova-display-protocol` e `nova-ui-core` su Linux; scenario `scrivania`. Il dettaglio è in [Scrivania](../apps/scrivania.md#prove).
