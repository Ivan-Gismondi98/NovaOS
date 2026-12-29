# 0319 — Cronologia degli appunti

- **Stato:** Approvata, dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Responsabile del progetto, 29 dicembre 2026: l'elenco dei testi copiati o tagliati dall'ultimo avvio, con Sistema+V, da cui sceglierne uno e incollarlo. Si svuota allo spegnimento e non contiene password. Le righe segnate con * sono scelte di chi l'ha realizzata
- **Riferimenti:** decisioni [0151](0151-selezione-e-appunti-nei-campi.md), [0262](0262-ricerca-da-una-finestra-di-windows.md), [0317](0317-appunti-in-comune-con-il-computer.md) e [0318](0318-incollare-nei-programmi-linux-e-nel-terminale.md)

## Contesto

Gli appunti contengono un testo solo: chi ne copia un altro perde il primo. In Windows si ritrova con Windows+V.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Come si apre | Sistema+V, e Ctrl+Alt+V * | In una finestra di Windows la prima apre la cronologia di Windows |
| Che cosa contiene | I testi copiati o tagliati, dal più recente, ognuno una volta | Richiesta |
| Limiti * | 50 testi, 8 MiB in tutto | La memoria del servizio grafico |
| Dove sta * | Solo nella memoria del servizio grafico, mai sul disco | Non resta nulla da cancellare |
| Quando si svuota | Allo spegnimento, e quando l'utente esce * | Chi entra dopo non deve leggerla |
| Password | Non entrano | [RustyVault](../apps/rustyvault.md) le copia con `CopyBriefly` |
| Chi la legge * | Solo la scrivania, che riceve l'inizio di ogni testo e non il resto | Le applicazioni continuano a vedere gli appunti con le regole di prima |
| Come si incolla * | Il testo scelto torna negli appunti, e il servizio preme Ctrl+V nella finestra in uso; Ctrl+Maiusc+V in un terminale | Funziona con ogni programma, anche per Linux |

## Alternative

- **Conservarla sul disco, cifrata.** Resterebbe dopo lo spegnimento, contro la richiesta.
- **Un'applicazione a parte.** Dovrebbe poter leggere tutto ciò che si copia, sempre.

## Conseguenze

- Un'applicazione non può più usare Ctrl+Alt+V, se l'utente non cambia la scorciatoia. Chi l'aveva già data ad altro conserva la propria scelta.
- Una password copiata da un programma che non la dichiara tale entra nell'elenco, come ogni altro testo.
- Con `cargo nova desktop` ci entrano anche i testi arrivati da Windows, ma solo quelli incollati in NOVA OS.
- Un singolo testo non si può ancora togliere dall'elenco.
