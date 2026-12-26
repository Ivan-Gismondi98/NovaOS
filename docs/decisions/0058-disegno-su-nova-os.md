# 0058 — Disegno dell'interfaccia su NOVA OS

- **Stato:** Librerie approvate; dettagli proposti, da approvare con la pull request
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, per `vello_cpu` e `parley` (G-07) e per la tappa 12.4 del piano della Fase 12
- **Riferimenti:** specifica, Fase 12; [librerie grafiche](../design/NOVA_GRAPHICS_LIBRARIES.md); decisioni [0022](0022-libreria-standard.md) e [0052](0052-registri-vettoriali.md)

## Contesto

Le librerie scelte erano provate solo su Linux. Prima di costruire il servizio grafico bisognava sapere se funzionano dentro NOVA OS e se disegnano le stesse cose.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programma di prova | Il prototipo stesso, compilato per NOVA OS senza versioni separate | Ciò che si prova è lo stesso codice, caratteri e icone compresi |
| Confronto | Le tre schermate devono coincidere con quelle di Linux byte per byte | Un calcolo vettoriale errato può cambiare un solo pixel |
| Istruzioni usate nel confronto | SSE2 su entrambi i sistemi | Con istruzioni diverse 2 pixel su 2 milioni cambiano di un'unità, senza che sia un errore |
| Schermate insieme | Un thread per tema | Calcoli diversi si alternano sugli stessi processori: si provano anche i registri salvati dal kernel |
| Sfondi e icone | In una cartella indicata da `NOVA_RISORSE` | Il programma non raggiunge altri file |

## Conseguenze

- `vello_cpu` e `parley` restano la scelta. Il gruppo di riserva non è più necessario: si può togliere quando il servizio grafico sostituirà il prototipo.
- Un disegno completo con SSE2 richiede su Linux lo stesso tempo che con AVX2: AVX non è urgente.
- Gli scenari compilano anche il prototipo, due volte: la prima esecuzione dura circa due minuti in più.

## Verifica

Scenario `grafica`. Le schermate restano in `target/nova/nova-grafica/`.
