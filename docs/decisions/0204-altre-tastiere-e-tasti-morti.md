# 0204 — Altre tastiere e tasti morti

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV8; decisione [0200](0200-disposizione-della-tastiera.md), che completa

## Contesto

La decisione 0200 prevedeva solo le tastiere italiana e americana. Quelle francese, spagnola e tedesca hanno tasti morti: si preme l'accento, poi la lettera.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Disposizioni | Britannica, francese, spagnola e tedesca | Sono le più diffuse vicino all'Italia. Nessuna richiede una libreria |
| Segni su AltGr | Quelli stampati sui tasti | Le tabelle di Linux ne aggiungono altri che nessuno vede sulla tastiera |
| Tasti morti | Acuto, grave, circonflesso e dieresi | Sono quelli presenti in queste disposizioni |
| Lettera senza quell'accento | Si scrivono l'accento e la lettera | Nulla di ciò che si preme va perso |
| Accento da solo | Con lo spazio | È la consuetudine di Windows e Linux |
| Che cosa annulla l'accento | Un tasto che non scrive, o un'altra finestra | L'accento non finisce dove non lo si aspetta |
| Dove si compone | Nel servizio grafico | Le applicazioni ricevono il carattere già pronto |

## Conseguenze

- Nelle scorciatoie le cifre restano quelle della fila in alto, anche nella tastiera francese dove si scrivono con Maiusc. Le lettere seguono la disposizione: Sistema+A è dove è stampata la A.
- Mentre un accento aspetta la sua lettera non si vede nulla.
- Alla schermata di accesso il pulsante passa da una disposizione all'altra, in cerchio.

## Verifica

Su Linux: tasti stampati, accenti, annullamento, Bloc Maiusc. I caratteri semplici e con Maiusc sono stati confrontati, tasto per tasto, con le tabelle `xkeyboard-config` di Linux: coincidono, tranne la tilde francese su `²`, che sui tasti non è stampata, e il tasto accanto al Maiusc sinistro, che le tastiere americane non hanno. In QEMU, scenario `scorciatoie`: `anna` sceglie quella spagnola e scrive `é` con due tasti.
