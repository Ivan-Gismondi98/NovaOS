# 0285 — Profili di sistema

- **Stato:** Da rivedere: scelta con la delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, cap. 7.3, 41.3-41.5 e Allegato A, cap. 7; [thread e scheduler](0008-thread-e-scheduler.md), [limiti delle risorse](0032-limiti-delle-risorse.md), [preferenze](../services/preferenze.md)

## Contesto

La specifica elenca sei profili: Balanced, Performance, Efficiency, Gaming, Creative e Development. Devono essere regole fisse dello scheduler, scelte da chi usa il computer, senza lasciare fermo nessun programma. Finora il sistema ne aveva uno solo, senza nome.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Presentare tutti e sei i profili | Elenco completo | Tre sarebbero nomi diversi per lo stesso comportamento |
| Cambiare anche la durata dei turni e le classi prioritarie | Effetto più forte | Audio e driver potrebbero saltare; molte più prove |
| **Tre profili che cambiano solo il lavoro in secondo piano** | Effetto misurabile, nessun rischio per ciò che è urgente | Gaming, Creative e Development mancano |
| Limitare il numero dei processori usati | Semplice da spiegare | Un solo programma pesante ne risentirebbe anche in primo piano |

## Decisione

| Profilo | Nelle Impostazioni | Secondo piano, se il processore è conteso | Secondo piano, se il processore è libero |
|---|---|---|---|
| `Balanced`, iniziale | Equilibrato | Un ottavo del tempo di un'applicazione | Tutto il tempo che vuole |
| `Performance` | Prestazioni | Un trentaduesimo | Tutto il tempo che vuole |
| `Efficiency` | Efficienza | Un ottavo | Al massimo un quarto dei processori: il resto del tempo riposano |

- **Secondo piano** sono le classi `Background` e `Idle` dello [scheduler](../kernel/thread.md). Oggi vi lavorano le [copie di sicurezza](../storage/copie-di-sicurezza.md) e la ricerca degli aggiornamenti.
- **Nessuno resta fermo.** Un profilo cambia la quota, mai la toglie. Le classi `Critical`, `Realtime` e `Interactive` non cambiano.
- Con Efficienza la trasparenza automatica resta spenta. Chi l'ha accesa di proposito la conserva.
- **Chi può cambiarlo:** la chiamata `SetProfile` richiede l'handle dell'intero computer con il diritto di scrittura, che ha solo il programma iniziale. L'utente sceglie nelle Impostazioni; il servizio delle preferenze salva e avvisa il programma iniziale. Un'altra applicazione non ha nessuna delle due strade.
- Il profilo è una preferenza di ogni utente. Alla fine della sessione torna `Balanced`.

## Conseguenze

- Gaming, Creative e Development restano da fare: avranno un nome solo quando avranno un effetto proprio. Aggiunti poi con la [decisione 0346](0346-profili-gaming-creative-e-development.md).
- In QEMU si misura il tempo di processore, non i watt. Il risparmio reale va misurato su un computer fisico.
- I Controlli rapidi non mostrano ancora il profilo.
- È reversibile: togliendo la riga `energia` dalle preferenze vale `Balanced`, identico al comportamento precedente.

## Verifica

Scenario `profili`: due processori, programmi veri nelle due classi, tempo misurato dal kernel. Scenario `impostazioni`: la scelta nella pagina arriva al kernel, finisce con la sessione e resta sul disco. Scenario `servizi`: un programma senza il diritto viene rifiutato.
