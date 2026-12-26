# 0084 — Più schermi

- **Stato:** Tappa approvata; dettagli scelti per delega, da rivedere
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 12: tappa 12.8
- **Riferimenti:** specifica, cap. 17; Fase 12; decisioni [0050](0050-finestre.md), [0055](0055-schermi.md) e [0062](0062-servizio-grafico.md)

## Contesto

Il servizio grafico prevedeva più schermi, ma erano provati solo i calcoli. Con due schermi veri sono emersi tre difetti: una finestra tornata da uno schermo scollegato mostrava solo un lembo, uno schermo troppo grande interrompeva il servizio, e il secondo di due schermi 4K restava spento quando cambiava il primo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Schermo scollegato | Le finestre che conteneva tornano intere su uno di quelli rimasti | L'utente non deve cercarle |
| Schermo ricollegato | Le finestre restano dove sono | Ricordare la posizione per ogni schermo richiede le Impostazioni (Fase 13) |
| Schermo che non sta nella memoria | Resta spento, con un messaggio nel registro. Il servizio si ferma solo se nessuno schermo è utilizzabile | Collegare uno schermo non deve togliere l'altro |
| Memoria del servizio | 56000 pagine, circa 218 MiB, invece di 32000 | Due schermi 4K con sfondo, cornici e testi |
| Cambio di uno schermo | Prima si libera la memoria di quelli cambiati, anche nel driver. Uno schermo solo spostato conserva sfondo e immagine | Vecchie e nuove immagini insieme non starebbero nel limite |

## Alternative scartate

- **Sfondo condiviso tra gli schermi.** Dimensioni diverse richiedono comunque immagini diverse, e ridurle a ogni ridisegno costerebbe tempo.
- **Limite senza controllo.** Il servizio potrebbe esaurire la memoria del computer.

## Conseguenze

- Uno schermo che cambia dimensione resta nero finché non è pronta la nuova immagine.
- Gli schermi stanno uno accanto all'altro, nell'ordine della scheda.
- Il limite viene riservato per intero, anche se il servizio ne usa meno: con 512 MB di memoria i programmi con finestre possono non trovare posto. Le macchine di prova con finestre hanno quindi 1024 MB. Adattare i limiti alla memoria del computer spetta alla tappa P2 della REV19, non ancora approvata.

## Verifica

Prove di regole e composizione su Linux; scenario `due-schermi`.
