# 0318 — Copiare e incollare nei programmi per Linux e nel terminale

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Origine:** prova del responsabile del progetto su un computer Windows, 29 dicembre 2026: in WordCraft copia e incolla non funzionavano, nel terminale solo con il tasto destro
- **Riferimenti:** decisioni [0159](0159-rustyterminal.md), [0231](0231-finestre-dei-programmi-linux.md) e [0310](0310-programmi-linux-con-vulkan.md)

## Contesto

WordCraft, come altri programmi in Rust, non usa gli appunti attraverso la propria finestra: apre ogni volta un'altra connessione e chiede il protocollo `ext_data_control_v1`, che NOVA OS non offriva. Quel protocollo è nato per i gestori degli appunti, che altrove leggono tutto in ogni momento.

RustyTerminal seguiva l'uso di Linux, Ctrl+Maiusc+C e Ctrl+Maiusc+V. Chi viene da Windows prova Ctrl+C e Ctrl+V.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programmi per Linux | `ext_data_control_v1`, solo per gli appunti del sistema | È quello che le librerie cercano per primo |
| Chi può leggere | Le regole di sempre: finestra in uso, e poi permesso oppure Ctrl+V | Il protocollo è una strada in più, non un permesso in più |
| Connessione senza finestre | Copia e incolla a nome della finestra dello stesso programma | Il servizio grafico decide guardando le finestre |
| Dopo una copia | Il programma sa subito che il testo è stato preso | Senza, resterebbe un thread in attesa per ogni copia |
| WordCraft | Il manifesto chiede anche di leggere gli appunti | Serve al pulsante «Incolla» della barra; Ctrl+V funziona anche senza |
| Ctrl+C nel terminale | Copia se c'è del testo selezionato, altrimenti arriva al programma | Come il terminale di Windows. Dopo la copia la selezione sparisce, quindi il secondo Ctrl+C interrompe |
| Ctrl+V nel terminale | Incolla, con la stessa domanda se le righe sono più di una | Le combinazioni con Maiusc restano |

## Alternative

- **Correggere solo WordCraft.** Si distribuisce la versione ufficiale, non modificata; e altri programmi hanno la stessa abitudine.
- **Il protocollo per ogni programma, senza controlli.** Un programma leggerebbe anche ciò che l'utente copia altrove.

## Conseguenze

- Un programma nel terminale non riceve più Ctrl+V. Alcuni editor lo usano per i caratteri speciali o per le selezioni a colonna.
- Il testo selezionato con il mouse non si incolla con il pulsante centrale, come prima.
