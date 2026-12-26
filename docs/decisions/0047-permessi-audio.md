# 0047 — Audio delle applicazioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate: il responsabile del progetto ha chiesto di proseguire in autonomia, tranne che per le fasi grafiche
- **Riferimenti:** specifica, cap. 27.1; Fase 11; decisioni [0030](0030-permessi.md), [0036](0036-permesso-di-rete.md) e [0046](0046-servizio-audio.md)

## Contesto

Il servizio audio esiste, ma le applicazioni non lo raggiungono. Va deciso che cosa possono fare e chi ne regola il volume.

## Alternative per la riproduzione

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Un permesso da chiedere | L'utente decide prima di sentire qualcosa | Una domanda per quasi ogni applicazione: ci si abitua a rispondere sempre sì, anche al microfono |
| **Sempre permessa, con un volume per applicazione** | Nessuna domanda inutile; il rimedio è immediato | Un'applicazione può suonare prima che l'utente la silenzi |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Microfono | Solo con il permesso `microfono`, già previsto | Senza permesso il servizio rifiuta |
| Volume per applicazione | La sessione apre un canale per ogni applicazione che avvia e ne conserva il numero | Serve lo stesso numero per regolare il volume, sapere se registra e toglierle il microfono mentre è in uso |
| Volume generale | Solo la sessione dell'utente | Un'applicazione non deve poter silenziare le altre |
| Computer senza scheda audio | Il servizio non parte e la sessione non ne riceve il canale | Il resto del sistema funziona comunque |

## Conseguenze

- I volumi scelti non si conservano ancora: servono prima i comandi nell'interfaccia.
- Il ritiro del microfono è immediato solo per chi conserva il numero dell'applicazione. Gli altri permessi valgono ancora dall'avvio successivo.

## Verifica

Scenario `permessi`. L'uso è descritto in [Servizio audio](../audio/servizio-audio.md) e [Permessi](../services/permessi.md).
