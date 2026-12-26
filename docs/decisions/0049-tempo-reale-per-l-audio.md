# 0049 — Tempo reale per l'audio

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate: il responsabile del progetto ha chiesto di proseguire in autonomia, tranne che per le fasi grafiche
- **Riferimenti:** specifica, cap. 27.1 e classi dello scheduler; Fase 11; decisioni [0008](0008-thread-e-scheduler.md), [0032](0032-limiti-delle-risorse.md) e [0046](0046-servizio-audio.md)

## Contesto

La scheda audio deve ricevere un periodo ogni 5 millisecondi. Con gli altri programmi che occupano i processori, driver e servizio non ci riuscivano. La classe Realtime esiste nello scheduler dalla Fase 4, ma nessun programma poteva riceverla: la decisione 0032 consente solo di abbassare l'urgenza.

## Misure

Due secondi di suono in QEMU senza KVM, con due processori e otto thread di altri programmi sempre attivi. Un'interruzione è un momento, più breve di 100 millisecondi, in cui la scheda ha finito il suono.

| Classe di driver e servizio | Suono preparato in anticipo | Durata | Interruzioni |
|---|---|---|---|
| Ordinaria, processori liberi | 20 ms | 1,99 s | 1 |
| Ordinaria | 20 ms | 2,8-3,4 s | 97-99 |
| Ordinaria | 40 ms | 2,7 s | 23 |
| Ordinaria | 60 ms | 2,7 s | 16 |
| **Tempo reale** | **20 ms** | **2,03 s** | **1-8** |
| Tempo reale | 10 ms | 2,1-2,3 s | 197-199 |

QEMU chiede il suono ogni 10 millisecondi: averne pronti solo 10 non basta, qualunque sia la priorità.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Preparare più suono in anticipo | Nessuna modifica al kernel | Più ritardo, e le interruzioni restano |
| Un diritto sul programma da avviare | Segue le capability | I programmi si leggono dal disco: chi li legge dovrebbe comunque avere il permesso di crearne il diritto |
| **Un permesso del processo, dato all'avvio** | Pochi controlli, in un solo punto | Un secondo tipo di permesso, accanto agli handle |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi assegna il tempo reale | Chi ha il permesso `Supervisor`: programma iniziale, gestore dei dispositivi e gestore dei servizi | Sono già responsabili di driver e servizi |
| Trasmissione del permesso | Solo se chi avvia lo indica | Un programma avviato normalmente non lo riceve, e la sessione dell'utente non lo ha |
| Chi lo richiede | Il driver nella propria dichiarazione, il servizio con `priorita = tempo-reale` | Dichiarazioni scelte dal sistema, non dalle applicazioni |
| Chi lo usa | Solo driver e servizio audio | Ogni aggiunta toglie prevedibilità alle altre |
| Suono in anticipo | Resta 20 millisecondi | È il minore che funziona in QEMU |

## Conseguenze

- Un servizio in tempo reale che non si ferma più può usare al massimo l'80% di un processore se altri attendono, come già stabilito dalla decisione 0008, finché il gestore non lo riavvia.
- Un programma avviato da un processo in tempo reale lo è a sua volta, se non si indica altro. Driver e servizio audio non ne avviano.
- Le applicazioni non possono avere il tempo reale: servirà un permesso dell'utente, quando ne esisteranno di musicali.
- I valori vanno misurati di nuovo su hardware reale.

## Verifica

Scenario `servizi`: chi ha il permesso avvia programmi in tempo reale e lo concede; chi viene avviato con un'altra priorità non può. Scenario `audio`: intera prova con i processori occupati. L'uso è descritto in [Servizio audio](../audio/servizio-audio.md).
