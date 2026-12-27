# 0105 — Trasparenza di finestre e pannelli

- **Stato:** Modalità approvate; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto per le tre modalità, Auto predefinita e la differenza mostrata nelle Impostazioni
- **Riferimenti:** specifica, Fase 13 e REV19, Allegato A; [materiali del Design System](../design/NOVA_DESIGN_SYSTEM.md#materiali-e-trasparenza); decisioni [0101](0101-preferenze-dell-utente.md) e [0104](0104-rustysettings-e-applicazioni-del-sistema.md)

## Contesto

Il prototipo su Linux sfoca ciò che sta dietro a ogni superficie, a ogni movimento. In 4K lo spostamento di una finestra supera così il tempo di un'immagine. Nel sistema vero finestre e pannelli erano ancora opachi, e la scelta dell'utente si conservava senza effetto.

## Decisione

Una superficie trasparente lascia vedere lo **sfondo sfocato**, mai le altre finestre. Il programma disegna il proprio fondo semitrasparente; il servizio grafico aggiunge lo sfondo, che ha sfocato una volta sola.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si vede dietro | Solo lo sfondo | I temi garantiscono la leggibilità rispetto allo sfondo; un'altra finestra può avere qualsiasi colore. La sfocatura non si ripete a ogni movimento |
| Sfocatura | Una sola ampiezza, 24 punti | I materiali ne prevedono due, 24 e 32: la differenza non si nota |
| Memoria | Lo sfondo sfocato è conservato rimpicciolito di 4 o 8 volte per lato | Pochi megabyte anche in 4K |
| Limite di Auto | Metà del tempo tra due immagini dello schermo più veloce | Sostituisce gli 8,3 ms fissi, che valevano solo a 60 Hz |
| Misura | Il servizio grafico compone, senza mostrarlo, uno schermo coperto da una finestra, con e senza trasparenza: tre volte, una riga ogni quattro | È il caso più lento. Si ripete quando cambiano gli schermi |
| Chi può leggere la misura | Ogni applicazione con una finestra | Un programma può già misurare da sé la velocità del computer |
| Contrasto aumentato | Superfici sempre piene | Lo prevede il Design System |

## Alternative scartate

- **Sfocare davvero ciò che sta dietro**, come nel prototipo. Più vicino ai riferimenti quando due finestre si sovrappongono, ma troppo lento in 4K senza una scheda grafica, e la leggibilità non sarebbe garantita. Si può riprendere con l'accelerazione grafica.
- **Trasparenza senza sfocatura.** I dettagli dello sfondo disturbano la lettura.
- **Una lista di computer adatti.** Una misura vale anche per quelli che non conosciamo.

## Conseguenze

- Un programma continua a non sapere che cosa ha dietro: riceve solo l'indicazione di lasciare trasparente il fondo.
- La scrivania dichiara il raggio degli angoli delle proprie superfici, così lo sfondo sfocato non esce dal bordo.
- Vicino al limite, due avvii possono dare ad Auto risultati diversi. Durante una sessione la scelta non cambia finché restano gli stessi schermi.
- Non è l'intelligenza artificiale a decidere: la regola è fissa.

## Verifica

Prove di `nova-compositor`, `nova-preferences`, `nova-display-protocol` e `rusty-settings` su Linux; scenario `impostazioni`, con una sessione trasparente confrontata punto per punto. I tempi su un computer fisico sono da misurare.
