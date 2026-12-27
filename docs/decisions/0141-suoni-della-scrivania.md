# 0141 — Suoni della scrivania e del Cestino

- **Stato:** Piano generale S1-S6 approvato; dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano dei suoni di sistema
- **Riferimenti:** REV18; decisioni [0059](0059-suoni-di-sistema.md) e [0140](0140-pagina-dei-suoni.md)

## Contesto

Finestre, menu, notifiche e Cestino esistono, ma non avevano un suono. Li conoscono la scrivania e RustyFiles, che non devono rallentare per un suono, né poter segnalare più del necessario.

## Decisione

La scrivania è un componente della sessione e segnala ogni evento. RustyFiles è un'applicazione: riceve un canale con cui segnala i due eventi del Cestino e i suoni generici di ogni applicazione, assegnato dalla sessione con `ShareFiles`.

Nessuno dei due attende la risposta. Con 4 richieste senza risposta, le successive si perdono.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Notifiche | Il suono lo segnala la scrivania quando mostra l'avviso | Non disturbare e le applicazioni silenziate valgono anche per il suono |
| Applicazione interrotta | `notifiche.avviso`, non `notifiche.errore` | Il sistema continua a funzionare |
| Volume | Suona quando il valore è in uso, e trascinando il cursore solo per l'ultimo | Fa sentire il livello scelto |
| Finestre ritrovate dopo un guasto | Nessun suono | L'utente non le ha aperte |
| Copie | Suonano la fine e l'errore, non l'interruzione voluta | Chi interrompe lo sa già |
| Conferme | Solo prima di qualcosa che non si può annullare, o se l'uscita è bloccata | Un suono a ogni domanda stancherebbe |
| Blocco e sblocco | Li segnala il programma iniziale | È lui a decidere quando lo schermo si sblocca |
| Finestra ingrandita | Solo quando si ingrandisce | Manca un suono per il ritorno |
| Cestino svuotato | Anche eliminando l'ultimo elemento | Il risultato è lo stesso |

## Alternative scartate

- **Dare a RustyFiles il canale della scrivania.** Potrebbe imitare qualsiasi avviso del sistema.
- **Attendere la risposta del servizio.** Un guasto dell'audio bloccherebbe la scrivania.

## Verifica

Prove di `nova-desktop` e `rusty-files` su Linux; scenari `suoni-scrivania`, `accesso` e `permessi`. Il dettaglio è in [Suoni di sistema](../audio/suoni-di-sistema.md#prove).
