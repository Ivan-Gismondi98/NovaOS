Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 20.1 | 15.1 | 16.0 | 16.2 | 5.3 | 0.8 |
| vello_cpu + parley | 1920×1080, solido | 8.5 | 6.7 | 7.5 | 7.7 | 0.0 | 0.7 |
| vello_cpu + parley | 3840×2160, vetro | 48.2 | 43.8 | 48.4 | 49.9 | 10.5 | 2.3 |
| vello_cpu + parley | 3840×2160, solido | 23.8 | 22.4 | 23.5 | 24.3 | 0.0 | 2.3 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 41.0 | 24.0 | 25.4 | 25.8 | 5.2 | 0.8 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.5 | 11.7 | 12.7 | 13.6 | 0.0 | 0.8 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 138.1 | 82.7 | 86.5 | 91.9 | 10.4 | 2.7 |
| tiny-skia + cosmic-text | 3840×2160, solido | 46.4 | 45.4 | 49.2 | 50.8 | 0.0 | 2.3 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 0.3 | 0.3 | 0.3% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.3 | 0.4 | 0.4% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 2.5 | 3.0 | 19.0% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 0.3 | 0.4 | 0.3% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 0.4 | 0.5 | 0.4% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 8.3 | 9.9 | 19.0% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 0.2 | 0.2 | 0.3% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.1 | 0.2 | 0.4% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 3.0 | 3.4 | 19.0% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 0.4 | 0.5 | 0.3% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 0.3 | 0.3 | 0.4% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 12.3 | 13.5 | 19.0% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (153 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (153 comandi) | 0.03 |
