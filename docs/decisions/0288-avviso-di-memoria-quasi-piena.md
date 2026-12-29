# 0288 — Avviso del kernel quando la memoria sta finendo

- **Stato:** Approvata
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, il 29 dicembre 2026, con il riepilogo del lavoro svolto per sua delega
- **Riferimenti:** REV19, Allegato A, cap. 8; decisioni [0032](0032-limiti-delle-risorse.md), [0154](0154-rustymonitor.md) e [0210](0210-memoria-delle-applicazioni.md); [piano della prima tappa](https://claude.ai/artifact/RsbFnHREHN3fhrsejuyULv)

## Contesto

La REV19 chiede una risposta progressiva quando la memoria scarseggia. Il gestore delle applicazioni sa quanta ne resta solo se lo domanda: per accorgersene in tempo dovrebbe farlo di continuo, anche con il computer fermo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Come lo si sa | Una chiamata, `WatchMemory`, segnala un evento quando le pagine in uso escono da un intervallo | L'evento si attende insieme agli altri. Nessun lavoro finché non succede nulla |
| Quante volte | Una sola, poi si chiede di nuovo | Chi oscilla attorno a una soglia non riceve segnali di continuo |
| Quale memoria | Quella del programma che chiede, con i programmi che ha avviato | È il conto che `GetUsage` dà già. Di altri programmi non si viene a sapere nulla, quindi non serve un permesso |
| Quando si segnala | Al primo ritorno a un programma dopo il superamento | Chi conta le pagine può tenere dei blocchi del kernel: lì si lascia solo un segno |
| Soglie | Le sceglie chi chiede | Il kernel misura, i servizi decidono, come proposto nella REV19, cap. 4.2 |

## Alternative

- **Chiederlo a intervalli.** Nessuna modifica al kernel, ma tiene sveglio il processore, e tra una domanda e l'altra la memoria può già essere finita.
- **Rifiutare le richieste oltre una soglia.** Un'applicazione si interromperebbe prima, non dopo.

## Conseguenze

- Da solo l'avviso non libera nulla: lo useranno il gestore delle applicazioni e la scrivania.
- Un processo ha una sola richiesta alla volta. Le librerie che la volessero usare insieme dovrebbero accordarsi.
- L'avviso può arrivare con qualche millisecondo di ritardo: non sostituisce il controllo di ogni richiesta di memoria.

## Verifica

Prove di `nova-memory` sui limiti. In QEMU, scenario `servizi`: memoria che cresce e diminuisce, anche per un programma avviato, avviso unico, limite già superato, handle errati, richiesta tolta. Le chiamate a caso dello scenario `chiamate` comprendono questa.
