# 0057 — Dispositivi di input

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** il responsabile del progetto, come tappa 12.3 del piano della Fase 12; i dettagli da Claude, con le opzioni consigliate
- **Riferimenti:** specifica, Fase 12 e REV17; decisioni [0013](0013-gestore-dei-dispositivi.md), [0050](0050-finestre.md) e [0055](0055-schermi.md)

## Contesto

Clic, gesti e scorciatoie si basano su eventi nell'ordine giusto e con il loro istante. Chi li riceve vede tutto ciò che l'utente scrive, comprese le password.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Contenuto | Eventi fisici, senza disposizione, ripetizione né gesti | Le regole stanno in un solo posto, sopra i driver, senza privilegi |
| Codici dei tasti | Pagina 7 delle tabelle USB HID | Sono gli stessi delle tastiere USB e del protocollo delle finestre |
| Istante | Misurato dal driver quando si sveglia per l'evento | Un destinatario lento non altera la durata di una pressione |
| Eventi simultanei | Gruppi indivisibili, movimenti prima dei pulsanti | Un clic non può valere nella posizione precedente |
| Trasporto | Messaggi letti a gruppi, con un avviso | Bastano per migliaia di eventi al secondo; la memoria condivisa aggiungerebbe solo complessità |
| Destinatario lento | Gli eventi persi si dichiarano | Un tasto non resta premuto per sempre |
| Destinatario | Uno solo; chi subentra riparte da zero | Nessuno riceve ciò che era destinato ad altri |
| Traduzione | In una libreria separata, senza codice `unsafe` | Si prova su Linux |

## Conseguenze

- Il servizio grafico è l'unico programma che può vedere ogni tasto: il suo canale non va mai ceduto.
- Un driver USB futuro userà lo stesso protocollo.

## Alternative

- **Eventi di Linux così come arrivano:** nessuna traduzione, ma ogni driver futuro dovrebbe imitarli.
- **Consegnare già caratteri:** la disposizione starebbe nel driver, e cambiarla richiederebbe di riavviarlo.

## Verifica

Test di `nova-input` e `nova-evdev`, scenario `input`. Uso e limiti sono in [Tastiere, mouse e schermi tattili](../drivers/input.md).
