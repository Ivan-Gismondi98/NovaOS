# 0133 — Panoramica delle finestre

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0102](0102-barra-dock-e-ripartenza.md), [0130](0130-gesti-scelti-dall-utente.md) e [0132](0132-desktop-virtuali.md)

## Contesto

La panoramica mostra insieme tutte le finestre di un desktop. La scrivania ne conosce il titolo, ma non deve poterne leggere il contenuto: solo un permesso dell'utente lo consente a un programma.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi disegna le anteprime | Il servizio grafico. La scrivania indica solo quale finestra va in quale riquadro | Il contenuto delle finestre non arriva a nessun altro programma |
| Quanto spazio | Lo schermo tranne barra e dock, sopra le finestre | Barra e dock restano utilizzabili |
| Finestre coperte | Non si disegnano mentre la panoramica è aperta | Una sola immagine da comporre, e nulla di confuso sotto il vetro |
| Quante | Fino a 24 per desktop. Delle altre si indica il numero | Di più sarebbero troppo piccole per riconoscerle |
| Aggiornamento | Le anteprime seguono il contenuto mentre cambia | Si vede quando un lavoro finisce |
| Come si apre | Sistema+Tab, il gesto del profilo, il menu Finestre | Mouse, tocco e tastiera |
| Desktop | In alto, con un pulsante per aprirne uno | Un solo posto per finestre e desktop |

## Alternative scartate

- **Dare le immagini alla scrivania.** Più semplice da disporre, ma un difetto della scrivania esporrebbe tutto ciò che è aperto.
- **Una panoramica disegnata per intero dal servizio.** Componenti, testo e tastiera andrebbero riscritti fuori dalla libreria comune.

## Conseguenze

- Se la scrivania si interrompe, la panoramica si chiude e le finestre tornano visibili.
- Le anteprime si riducono facendo la media dei punti: il testo piccolo resta riconoscibile, non leggibile.
- Con più schermi la panoramica sta sul primo.
- Nessuna animazione, e le finestre non si trascinano da un desktop all'altro: si usa il menu Finestre.
