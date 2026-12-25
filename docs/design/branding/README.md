# Marchio

Le regole d'uso sono nelle [linee guida del marchio](../NOVA_BRAND_GUIDELINES.md). **La versione definitiva è pronta e attende l'approvazione visiva.**

## Master

I tredici SVG in `logo/` hanno solo contorni, senza font né filtri.

| File | Uso |
|---|---|
| `simbolo.svg` | N con orbita e stella, da 64 px |
| `simbolo-semplificato.svg` | N piatta, da 16 px |
| `completo-*`, `orizzontale-*`, `verticale-*` | Simbolo e scritta, per fondo chiaro o scuro |
| `monocromatico-chiaro.svg`, `monocromatico-scuro.svg` | Un solo colore |
| `icona-applicazione.svg`, `icona-applicazione-scura.svg` | Icona quadrata |
| `anteprima-sociale.svg` | Anteprima 1280×640 |

![Logo completo su fondo scuro](export/web/anteprima-sociale.png)

## Esportazioni

`export/` contiene 41 file: PNG da 16 a 1024 px, favicon e bitmap per l'avvio. Non si modificano a mano:

```sh
python3 scripts/design/esporta_marchio.py
```

Lo script richiede resvg 0.51.0, nel `PATH` o nella variabile `RESVG`.

## Studio iniziale

`studio/` conserva la prova di ricostruzione che ha preceduto i master.

| File | Contenuto |
|---|---|
| `studio/simbolo-completo.svg` | N a nastro con orbita e stella |
| `studio/simbolo-semplificato.svg` | N per dimensioni ridotte |
| `studio/simbolo-monocromatico.svg` | Un solo colore, ereditato con `currentColor` |
| `studio/icona-applicazione.svg` | Icona quadrata |
| `studio/scritta.svg` | "NOVA OS" disegnato, senza font |
| `studio/confronto.png` | Confronto con il riferimento e prova da 128 a 16 pixel |

![Confronto fra riferimento e studio SVG](studio/confronto.png)
