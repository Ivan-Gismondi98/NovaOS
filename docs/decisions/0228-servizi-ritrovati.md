# 0228 — Servizi ritrovati dopo un'interruzione

- **Stato:** Approvata per delega, da rivedere
- **Data:** 2026-12-28
- **Approvata da:** Claude, su delega di Ivan Gismondi per la notte del 27 dicembre
- **Riferimenti:** decisioni [0036](0036-permesso-di-rete.md), [0046](0046-servizio-audio.md) e [0063](0063-gestore-delle-applicazioni.md)

## Contesto

Un servizio che si interrompe riparte da solo, ma i canali verso quello di prima restano chiusi. La sessione riceveva i propri all'ingresso, una volta sola: dopo un guasto della rete o dell'audio nessuna applicazione li trovava più, nemmeno se riaperta, finché l'utente non usciva e rientrava. La decisione 0036 lo indicava come problema da risolvere.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Come ritrovare un servizio | **Un ingresso unico verso il programma iniziale, che concede un altro canale a chi ne dice il nome** | Come già per schermo, preferenze e VPN, ma uno solo per sei servizi |
| | Un ingresso per ogni servizio | Sei canali in più da attendere, per qualcosa che accade di rado |
| | Il programma iniziale invia da sé un canale nuovo | La sessione dovrebbe attendere anche questo, e i canali di un servizio che non usa si accumulerebbero |
| Quando | **Alla richiesta successiva che ne ha bisogno** | Nessun controllo periodico |
| Quali servizi | **Rete, audio, suoni, orologio, pacchetti, aggiornamenti** | Non conservano nulla che dipenda dalla password |
| Applicazioni già aperte | **Per ora vanno riaperte** | Serve un ingresso per ogni applicazione e una modifica alla libreria standard. Le connessioni aperte si perderebbero comunque |

## Decisione

Come descritto in [Se un servizio si interrompe](../apps/gestore-delle-applicazioni.md#se-un-servizio-si-interrompe). Il protocollo è in `services/nova-session-door`.

## Conseguenze

- Il gestore attende che il servizio riparta: per quel tempo, di solito meno di un secondo, non risponde ad altre richieste.
- Un servizio abbandonato dopo troppe interruzioni resta assente, come prima.
- La sessione può chiedere solo ciò che ha già ricevuto all'ingresso: non ottiene diritti in più.

## Verifica

Scenario `servizi-ritrovati` in QEMU, con i veri servizi di rete e audio che si interrompono a comando. Per suoni, orologio, pacchetti e aggiornamenti il codice è lo stesso, ma nessuna prova li interrompe durante una sessione.
