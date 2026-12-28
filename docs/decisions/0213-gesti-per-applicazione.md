# 0213 — Gesti diversi in una sola applicazione

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV19, cap. 3.1; decisioni [0109](0109-gesti-in-un-servizio.md) e [0178](0178-profili-salvati.md)

## Contesto

La REV19 chiede regole valide per una singola applicazione. Devono prevalere su quelle globali e legarsi all'identità verificata dell'applicazione, non al nome mostrato. Finora ogni utente aveva un solo elenco di gesti.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si può cambiare | I gesti con tre o quattro dita, uno per uno | Quelli con una o due dita sono già dell'applicazione. Scorciatoie, clic sul titolo e pressioni restano uguali ovunque, così si imparano una volta |
| Quando vale | Se il primo dito tocca la finestra di quell'applicazione | Un gesto iniziato non cambia destinatario. Il puntatore o la finestra in uso possono essere altrove |
| Identità | L'identificativo che il gestore delle applicazioni comunica al servizio grafico quando la avvia | L'applicazione non può dichiararlo. Una installata non può prendere quello di un'applicazione del sistema |
| Operazioni | Le stesse dei gesti globali, con in più «Come altrove» | Nessuna è distruttiva, e nessuna dà poteri all'applicazione |
| Dove si conserva | Nella stessa preferenza dei gesti, una riga per ogni scelta | I profili salvati le comprendono già |
| Applicazione rimossa | Le scelte restano e si possono togliere | Tornano utili se viene installata di nuovo |

Le regole di accessibilità vengono prima: con «Solo gesti semplici» non vale nessuna di queste scelte. Ctrl+Alt+Esc le sospende tutte, come le altre.

## Alternative

- **Un profilo intero per ogni applicazione.** Più potente, ma cambierebbero insieme gesti che l'utente si aspetta uguali.
- **La finestra in uso invece di quella toccata.** Con due finestre affiancate il gesto avrebbe effetto su quella che non si sta toccando.
- **Lasciare che sia l'applicazione a proporre i propri gesti.** Richiede un'interfaccia per le applicazioni e il consenso dell'utente. Va deciso a parte.

## Conseguenze

- Il servizio dei gesti riceve l'identificativo dell'applicazione toccata. Non riceve titolo né contenuto della finestra.
- Chi avvia un programma ne comunica l'identificativo al servizio grafico. Per i programmi che non sono applicazioni resta vuoto.

## Verifica

Vedi [Impostazioni di interazione](../design/NOVA_INTERACTION_SETTINGS.md#prove). Con dita vere resta da provare su un computer con schermo tattile.
