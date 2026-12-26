# 0056 — Schermo del firmware

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** il responsabile del progetto, come tappa 12.2 del piano della Fase 12; i dettagli da Claude, con le opzioni consigliate
- **Riferimenti:** specifica, Fase 12; decisioni [0013](0013-gestore-dei-dispositivi.md) e [0055](0055-schermi.md)

## Contesto

Le schede grafiche fisiche non hanno ancora un driver, e uno difettoso può dover essere abbandonato. Il firmware lascia però un'immagine utilizzabile, che il kernel usa già per la schermata di avvio.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Forma | Un driver isolato, con lo stesso protocollo degli altri | Il servizio grafico non distingue i due casi |
| Scelta | Il gestore lo avvia per le schede grafiche di qualsiasi modello, se nessun driver è più preciso | Regola già esistente, nessun caso particolare |
| Accesso | Una chiamata del kernel, solo per chi non può usare la memoria con la scheda | Il driver riceve lo schermo e nient'altro |
| Ripristino | Nessuno, se il driver non ha toccato i registri | Un ripristino spegnerebbe lo schermo fino al riavvio |
| Scritture | Unite dal processore, anche per la schermata di avvio | Molto più veloci su memoria video vera |

## Conseguenze

- Dopo che un driver vero ha usato la scheda non si può tornare allo schermo del firmware senza riavviare.
- La scheda conserva l'accesso alla memoria che il firmware le aveva dato: alcune ne leggono l'immagine. Con l'isolamento attivo non raggiungerebbero più nulla, e lo schermo potrebbe spegnersi. Da verificare su computer reali.

## Alternative

- **Consegnare la memoria video come memoria condivisa:** il servizio grafico dovrebbe gestire un secondo tipo di schermo.
- **Tenere il driver nel kernel:** un errore fermerebbe tutto il sistema.

## Verifica

Test di `nova-screen` e `nova-abi`, scenario `schermo-avvio`.
