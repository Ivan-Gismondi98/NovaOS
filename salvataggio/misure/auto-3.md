Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 19.0 | 15.0 | 15.6 | 18.4 | 5.1 | 0.6 |
| vello_cpu + parley | 1920×1080, solido | 9.2 | 7.4 | 7.7 | 8.8 | 0.0 | 0.5 |
| vello_cpu + parley | 3840×2160, vetro | 52.3 | 46.5 | 49.0 | 54.2 | 10.6 | 2.2 |
| vello_cpu + parley | 3840×2160, solido | 27.1 | 24.7 | 27.1 | 29.2 | 0.0 | 2.3 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 39.7 | 24.2 | 25.2 | 27.2 | 5.1 | 0.6 |
| tiny-skia + cosmic-text | 1920×1080, solido | 14.0 | 12.0 | 15.5 | 19.6 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 147.6 | 84.6 | 89.8 | 102.0 | 10.5 | 2.2 |
| tiny-skia + cosmic-text | 3840×2160, solido | 48.8 | 46.6 | 53.2 | 73.2 | 0.0 | 2.1 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.8 | 1.9 | 3.4% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.6 | 0.6 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.3 | 5.7 | 24.3% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 3.8 | 5.5 | 3.0% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.1 | 1.1 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 14.7 | 15.7 | 24.1% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.1 | 3.3 | 3.4% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.7 | 9.2 | 24.3% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 9.0 | 9.6 | 3.0% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.4 | 1.5 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 29.5 | 30.5 | 24.1% |

Costo della trasparenza mentre si sposta una finestra, mediane.

| Tema | Schermo | Senza | Con | Differenza |
|---|---|---:|---:|---:|
| NOVA Pure | 1920×1080 | 2.4 | 5.2 | 2.9 |
| NOVA Pure | 3840×2160 | 7.4 | 14.4 | 7.0 |
| NOVA Cosmic | 1920×1080 | 2.5 | 5.4 | 2.9 |
| NOVA Cosmic | 3840×2160 | 7.8 | 15.1 | 7.3 |
| NOVA Deep Blue | 1920×1080 | 2.5 | 5.5 | 3.0 |
| NOVA Deep Blue | 3840×2160 | 7.9 | 15.6 | 7.7 |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (177 comandi) | 0.04 |
| tiny-skia + cosmic-text | Disposizione e scena (177 comandi) | 0.04 |
