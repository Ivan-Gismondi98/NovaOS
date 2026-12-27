# 0170 — Ingrandimento scelto dall'utente

- **Stato:** Presa dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, Fase 13; aggiorna la decisione [0101](0101-preferenze-dell-utente.md)

## Contesto

Il sistema sceglie l'ingrandimento di ogni schermo dalla sua densità: 100%, 150% o 200%. Chi vede poco poteva ingrandire solo il testo, e uno schermo che non dichiara le proprie misure resta al 100%.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si sceglie | Quanto ingrandire oltre al valore del sistema: 100%, 125%, 150% o 200% | Con due schermi diversi ognuno conserva la propria proporzione |
| Di chi è | Di ogni utente, con le altre preferenze | Chi arriva dopo ritrova la scrivania normale |
| Schermi piccoli | L'ingrandimento si ferma quando resterebbero meno di 850x530 punti | Più in là le Impostazioni non ci starebbero, e non si potrebbe tornare indietro |
| Passi | Multipli del 25% | Una riga sottile resta larga un numero di pixel simile ovunque |
| Finestre aperte | Restano dov'erano sul monitor, e si restringono se non ci stanno | Il pulsante di chiusura resta visibile |
| Puntatore | Resta fermo sul monitor | Altrimenti salterebbe sotto la mano |
| Chi lo applica | Il servizio grafico, come per uno schermo appena collegato | Le applicazioni si ridisegnano già in quel caso: non cambia il protocollo |

## Alternative

- **Un valore per ogni schermo.** Più preciso, ma serve riconoscere un monitor quando torna. Si può aggiungere.
- **Ridurre sotto il valore del sistema.** Darebbe più spazio, con testo troppo piccolo per molti.

## Conseguenze

- A ogni cambio ogni finestra si ridisegna una volta.
- Una finestra ristretta non riprende da sola le dimensioni precedenti.

## Verifica

Su Linux: valori possibili per schermi da 640x480 a 4K, posizione di finestre e puntatore. In QEMU, scenario `ingrandimento`, con mouse e tocco. Su un monitor vero resta da giudicare la nitidezza.
