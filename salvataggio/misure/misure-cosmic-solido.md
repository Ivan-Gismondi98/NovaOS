Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 21.0 | 15.9 | 16.8 | 17.3 | 5.2 | 0.7 |
| vello_cpu + parley | 1920×1080, solido | 9.5 | 8.0 | 9.0 | 9.1 | 0.0 | 0.7 |
| vello_cpu + parley | 3840×2160, vetro | 57.5 | 47.5 | 52.8 | 61.8 | 10.4 | 2.2 |
| vello_cpu + parley | 3840×2160, solido | 28.2 | 26.3 | 29.0 | 30.0 | 0.0 | 2.4 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 40.6 | 24.6 | 27.4 | 36.2 | 5.2 | 0.8 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.7 | 12.4 | 13.4 | 13.7 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 146.7 | 85.0 | 90.5 | 94.6 | 10.5 | 2.4 |
| tiny-skia + cosmic-text | 3840×2160, solido | 51.0 | 48.4 | 55.4 | 57.0 | 0.0 | 2.4 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 0.3 | 0.4 | 0.2% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.3 | 0.4 | 0.4% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 2.5 | 2.8 | 19.0% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 0.5 | 0.6 | 0.2% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 0.5 | 0.5 | 0.4% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 8.6 | 9.4 | 19.0% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 0.3 | 0.4 | 0.2% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.2 | 0.2 | 0.4% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 3.1 | 3.3 | 19.0% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 0.5 | 0.6 | 0.2% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 0.3 | 0.3 | 0.4% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 11.8 | 13.2 | 19.0% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (170 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (170 comandi) | 0.03 |
