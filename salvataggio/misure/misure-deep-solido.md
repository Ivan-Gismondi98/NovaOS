Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 18.0 | 14.3 | 15.5 | 16.1 | 4.9 | 0.6 |
| vello_cpu + parley | 1920×1080, solido | 9.2 | 7.1 | 8.0 | 8.7 | 0.0 | 0.6 |
| vello_cpu + parley | 3840×2160, vetro | 50.6 | 43.8 | 45.3 | 47.4 | 10.2 | 2.3 |
| vello_cpu + parley | 3840×2160, solido | 27.1 | 24.0 | 25.8 | 26.7 | 0.0 | 2.5 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 37.3 | 23.8 | 26.0 | 26.5 | 5.0 | 0.7 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.3 | 12.1 | 13.0 | 13.9 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 137.9 | 83.8 | 88.4 | 90.5 | 10.3 | 2.6 |
| tiny-skia + cosmic-text | 3840×2160, solido | 54.2 | 47.7 | 52.1 | 52.9 | 0.0 | 2.4 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 0.4 | 0.5 | 0.7% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.3 | 0.4 | 0.4% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 2.5 | 2.9 | 19.0% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 0.5 | 0.8 | 0.6% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 0.4 | 0.5 | 0.4% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 8.8 | 10.0 | 19.0% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 0.4 | 0.5 | 0.7% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.2 | 0.2 | 0.4% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 3.2 | 4.0 | 19.0% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 1.0 | 1.1 | 0.6% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 0.3 | 0.3 | 0.4% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 12.1 | 13.9 | 19.0% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (157 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (157 comandi) | 0.03 |
