# 0108 — Controlli rapidi

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** specifica, Fase 13; REV8, cap. 6; decisioni [0063](0063-gestore-delle-applicazioni.md) e [0107](0107-notifiche.md)

## Contesto

I comandi usati più spesso devono stare in un solo pannello e agire davvero. La scrivania però non riceve i canali di rete e audio: con quelli potrebbe ascoltare il microfono o collegarsi a Internet.

## Decisione

La scrivania chiede al gestore delle applicazioni, che ha già quei canali. Il protocollo ha due sole richieste in più: leggere lo stato e cambiare il volume del computer. La risposta contiene sempre lo stato letto dal servizio, non quello richiesto.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Rete | Solo lo stato: collegata, in attesa, cavo scollegato | Spegnerla da qui richiede una scelta su chi può farlo |
| Volume | Di tutto il computer, fino allo spegnimento | È ciò che offre il servizio audio; va deciso se conservarlo per utente |
| Silenzioso | Muovere il cursore lo toglie | Chi alza il volume vuole sentire |
| Aggiornamento dello stato | Ogni due secondi, solo con il pannello aperto | Nessun lavoro quando non serve |
| Cambio non riuscito | Il cursore torna al valore vero, con un avviso | Nulla di finto |
| Sistema | Versione in uso, e quella che il prossimo riavvio proverà | L'utente sa perché conviene riavviare |
| Ciò che manca | Una riga dice che luminosità, Bluetooth e batteria non sono disponibili | Un comando spento sembrerebbe un guasto |

## Alternative scartate

- **Canali di rete e audio alla scrivania.** Le darebbero molto più del necessario.
- **Un servizio dei controlli rapidi.** Un programma in più per due richieste.

## Conseguenze

- Il gestore attende la risposta di un servizio prima di passare alla richiesta successiva. Un servizio bloccato viene comunque sostituito.
- Luminosità, Bluetooth e batteria si aggiungeranno con i rispettivi driver.

## Verifica

Prove su Linux del protocollo e della scrivania; scenario `controlli` in QEMU, con una scheda di rete e una audio virtuali. Il dettaglio è in [Scrivania](../apps/scrivania.md#prove).
