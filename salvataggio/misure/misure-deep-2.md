Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 19.0 | 14.4 | 15.8 | 18.5 | 5.0 | 0.6 |
| vello_cpu + parley | 1920×1080, solido | 9.4 | 7.2 | 7.8 | 8.8 | 0.0 | 0.6 |
| vello_cpu + parley | 3840×2160, vetro | 50.6 | 44.3 | 46.4 | 49.1 | 10.3 | 2.3 |
| vello_cpu + parley | 3840×2160, solido | 27.8 | 24.4 | 26.4 | 35.5 | 0.0 | 2.4 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 43.3 | 24.0 | 26.0 | 26.5 | 5.1 | 0.7 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.0 | 12.0 | 13.9 | 18.7 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 142.8 | 84.0 | 88.4 | 94.3 | 10.3 | 2.3 |
| tiny-skia + cosmic-text | 3840×2160, solido | 49.3 | 50.3 | 56.1 | 66.1 | 0.0 | 2.6 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 2.2 | 2.7 | 4.3% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.5 | 0.5 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 6.4 | 7.9 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 5.2 | 7.0 | 3.9% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.0 | 1.4 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 16.9 | 18.7 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 4.0 | 4.2 | 4.3% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.7 | 9.5 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 12.8 | 19.3 | 3.9% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.3 | 1.5 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 30.1 | 33.0 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (157 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (157 comandi) | 0.03 |
