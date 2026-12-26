# 0048 — Cambio di scheda audio

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate: il responsabile del progetto ha chiesto di proseguire in autonomia, tranne che per le fasi grafiche
- **Riferimenti:** specifica, cap. 27.1; Fase 11; decisioni [0013](0013-gestore-dei-dispositivi.md) e [0046](0046-servizio-audio.md)

## Contesto

La specifica chiede che una scheda audio che si scollega non blocchi il sistema. Finora, se il driver si fermava, terminava anche il servizio, e i programmi già avviati restavano senza audio.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Riavviare il servizio, come prima | Nessun nuovo messaggio | Ogni programma perde le porte e deve riaprirle |
| Un canale diretto tra servizio e gestore dei dispositivi | Un passaggio in meno | Il servizio potrebbe chiedere anche dispositivi non suoi |
| **Il servizio chiede di nuovo le proprie risorse a chi gliele ha date** | Riceve solo ciò che ha dichiarato; vale per ogni servizio | Un nuovo messaggio, `RENEW` |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Scheda che si ferma | Si passa subito a un'altra, se c'è, e si chiede quella che manca | I programmi non se ne accorgono |
| Nessuna scheda | I suoni si perdono, ma nel tempo che avrebbero richiesto | Un programma non deve bloccarsi né correre |
| Registrazione senza scheda | La porta resta aperta e tace | Riprende da sola |
| Richieste | Dopo 0,2 secondi, poi sempre più rade fino a 20 | Una scheda assente non deve tenere occupato il sistema |
| Scelta della scheda | La prima adatta | Scegliere richiede un nome stabile per ogni scheda e l'interfaccia |
| Più schede con lo stesso driver | Chi chiede un driver indica quanti dispositivi saltare | Cambiamento minimo al protocollo esistente |
| Oggetti in un'attesa | Da 32 a 64 | Il servizio attende programmi, porte e più schede insieme; il limite coincide con quello degli handle |

## Conseguenze

- Al cambio di scheda si perdono al massimo i 20 millisecondi già preparati.
- Quando torna una scheda in più, il servizio le riapre tutte: si può sentire una breve interruzione.
- Collegare o togliere una scheda a computer acceso non è ancora riconosciuto: serve la gestione degli slot PCI, e poi l'USB.

## Verifica

Scenari `audio` e `servizi`. L'uso è descritto in [Servizio audio](../audio/servizio-audio.md).
