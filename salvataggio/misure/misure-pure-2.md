Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 19.6 | 14.3 | 16.7 | 20.1 | 5.1 | 0.7 |
| vello_cpu + parley | 1920×1080, solido | 9.2 | 7.1 | 8.3 | 9.2 | 0.0 | 0.8 |
| vello_cpu + parley | 3840×2160, vetro | 49.9 | 43.6 | 47.4 | 49.7 | 10.4 | 2.3 |
| vello_cpu + parley | 3840×2160, solido | 25.3 | 22.0 | 23.4 | 24.7 | 0.0 | 2.4 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 39.2 | 23.3 | 25.7 | 34.0 | 5.0 | 0.7 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.1 | 11.1 | 12.8 | 13.5 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 142.1 | 82.4 | 86.5 | 88.0 | 10.4 | 2.4 |
| tiny-skia + cosmic-text | 3840×2160, solido | 48.9 | 44.5 | 49.0 | 52.0 | 0.0 | 2.2 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.7 | 1.9 | 3.6% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.5 | 0.5 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 4.9 | 5.5 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 3.3 | 3.9 | 3.2% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 0.9 | 1.2 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 15.1 | 16.4 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.2 | 4.2 | 3.6% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 7.9 | 8.6 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 9.7 | 10.5 | 3.2% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.4 | 1.5 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 28.0 | 29.9 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (153 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (153 comandi) | 0.03 |
