# 0311 — Applicazioni aperte dalla shell

- **Stato:** Approvata
- **Data:** 29 dicembre 2026
- **Approvata da:** Responsabile del progetto, 29 dicembre 2026, con il piano per usare le applicazioni dal terminale: prima tappa. I dettagli qui sotto sono scelte di realizzazione
- **Riferimenti:** decisioni [0063](0063-gestore-delle-applicazioni.md), [0251](0251-shell.md) e [0284](0284-shell-dal-vivo.md)

## Contesto

Dalla shell si avviano solo i comandi del sistema. Il responsabile vuole aprire anche le applicazioni di RustyStore scrivendone il nome, «come dal dock», con i loro permessi.

Le domande sui permessi le fa la scrivania, che è anche l'unica a poter avviare un'applicazione: per questo RustyShot può leggere lo schermo senza chiederlo.

## Alternative

| Alternativa | Per | Contro |
|---|---|---|
| **La scrivania la apre su richiesta** | Stesse domande, stessi avvisi, stesso dock; nessun nuovo modo di avviare | La shell non sa se la finestra si è davvero aperta |
| Il gestore la avvia subito | La shell conosce l'esito | Senza domande: l'applicazione partirebbe senza i permessi non ancora scelti |
| La shell avvia il programma | Uscita nel terminale | L'applicazione avrebbe i permessi della shell, e la shell dovrebbe vederne i file |

## Decisione

- Il gestore dà alla shell di RustyTerminal un canale con una sola richiesta: `Open`, con il nome. La inoltra alla scrivania.
- La scrivania la tratta come un clic nel dock. La ignora se l'utente sta rispondendo a una domanda sui permessi, che altrimenti cambierebbe sotto le sue mani.
- RustyShot è esclusa.
- I programmi avviati dalla shell e quelli per Linux non ricevono il canale.
- La shell cerca prima tra i comandi. Per il resto serve una piccola [modifica a brush](../../third_party/README.md#brush-core-0003-applicazioni).

## Conseguenze

- Uno script letto dalla shell può aprire molte applicazioni di seguito. Restano il limite del gestore e il controllo della memoria.
- Aprire un documento da qui richiede di dire a un'applicazione che cosa mostrare: non fa parte di questa tappa.

## Verifica

Scenario QEMU `shell-dal-vivo`: mario apre Appunti; WordCraft, assente, e RustyShot danno un errore. anna apre Ricette, che chiede i propri permessi anche se la shell ne ha altri.
