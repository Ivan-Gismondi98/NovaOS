# 0051 — Effetti audio

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate: il responsabile del progetto ha chiesto di proseguire in autonomia, tranne che per le fasi grafiche
- **Riferimenti:** specifica, Fase 11, punto 5; decisione [0046](0046-servizio-audio.md)

## Contesto

La Fase 11 prevede "effetti e spatial audio", senza altri dettagli. Finora più suoni forti insieme venivano tagliati, quindi distorti. I programmi non possono ancora usare i registri per i numeri con la virgola.

## Alternative per la posizione

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Solo il volume dei due canali | Semplicissimo | Il suono sembra dentro la testa, e con una sorgente di lato se ne perde metà |
| **Volume e ritardo tra le orecchie** | Poche righe; funziona con cuffie e casse | Solo sinistra e destra |
| Filtri misurati su teste reali (HRTF) | Anche davanti, dietro, in alto e in basso | Raccolte di dati con licenze proprie, molto più calcolo, resa diversa per ogni persona |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Suoni oltre il massimo | Un limitatore, sempre attivo | Un suono più basso è meglio di uno distorto |
| Toni | Bassi e acuti, per tutto il computer | Due regolazioni comprensibili; un equalizzatore a più bande può arrivare con l'interfaccia |
| Posizione | Per programma, con volume e ritardo | Permetterà, per esempio, di seguire la finestra che suona |
| Calcolo | Numeri interi, senza librerie | Funziona oggi, con risultati identici su ogni computer |
| A riposo | Il suono passa identico, campione per campione | Chi non usa gli effetti non perde qualità |
| Chi decide | I toni chi controlla l'audio del computer, la posizione chi ha creato il programma | Come per i volumi |

## Conseguenze

- Dopo suoni troppo forti il volume resta un po' più basso per una frazione di secondo.
- L'audio spaziale completo resta fuori, finché non si sceglie una raccolta di dati con una licenza adatta.

## Verifica

Prove su Linux e scenario `audio`, che confronta campione per campione. L'uso è descritto in [Servizio audio](../audio/servizio-audio.md).
