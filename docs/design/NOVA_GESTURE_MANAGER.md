# NOVA Gesture Manager

Il servizio che riconosce i gesti con tre o più dita. I requisiti sono nella REV17 e nel cap. 3 della REV19, le scelte nella [decisione 0109](../decisions/0109-gesti-in-un-servizio.md), le regole di clic e gesti in [NOVA Interaction Engine](NOVA_INTERACTION_ENGINE.md).

| Parte | Compito |
|---|---|
| `graphics/nova-interaction` | Regole, soglie e profili |
| `graphics/nova-gestures` | Riconoscimento e messaggi; si prova su Linux |
| `services/nova-gesture-manager` | Il servizio |
| `graphics/nova-graphics-server`, `gestures.rs` | Collegamento, e ripresa dopo un guasto |

## Percorso di un gesto

```mermaid
sequenceDiagram
  participant S as Schermo tattile
  participant G as Servizio grafico
  participant M as Gesture Manager
  participant F as Finestra
  S->>G: dita
  G->>F: dita
  G->>M: posizione delle dita
  M->>G: il gesto è del sistema
  G->>F: annullato
  S->>G: dita alzate
  G->>M: posizione delle dita
  M->>G: operazione
```

Con una o due dita il gesto è dell'applicazione, che riceve ogni movimento. L'operazione parte quando le dita si alzano: fino ad allora il gesto si può abbandonare.

## Protocollo

Provvisorio, definito in `graphics/nova-gestures`, `message.rs`. A ogni richiesta segue una risposta, nello stesso ordine.

| Richiesta | Contenuto |
|---|---|
| `Frame` | Istante e cambiamenti: numero del dito, fase, posizione |
| `Reset` | Lo schermo tattile è scomparso o ha perso degli eventi |
| `Application` | L'identificativo dell'applicazione toccata dal primo dito, vuoto altrove. Vale per il gesto che comincia |
| `Configure` | Le [scelte dell'utente](NOVA_INTERACTION_SETTINGS.md): profilo e gesti cambiati |

| Risposta | Contenuto |
|---|---|
| Esito | Se il gesto è del sistema, e il nome dell'operazione se è finito |
| Rifiuto | La richiesta non segue il protocollo |

Le operazioni sono quelle di un elenco chiuso. Il servizio grafico chiude il collegamento se riceve un nome sconosciuto.

## Prove

Su Linux: gesti con una, due e tre dita, gesti diversi in una sola applicazione, gesti interrotti, messaggi errati, e il comportamento delle finestre senza il servizio.

In QEMU, scenario `interazione`, con lo schermo tattile virtuale:

- quattro dita verso l'alto chiedono la panoramica, e la finestra riceve solo l'annullamento;
- cinque dita fermano un servizio di prova: le finestre restano come prima e, dopo il riavvio, il gesto funziona di nuovo.

**Servono dispositivi fisici** per verificare precisione, comodità e riconoscimento con dita vere, e per qualunque gesto del touchpad: QEMU non ne offre uno.
