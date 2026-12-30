Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 30.9 | 13.5 | 15.4 | 15.8 | 4.8 | 0.6 |
| vello_cpu + parley | 1920×1080, solido | 8.0 | 6.2 | 7.2 | 7.9 | 0.0 | 0.5 |
| vello_cpu + parley | 3840×2160, vetro | 48.6 | 41.5 | 44.2 | 66.7 | 9.9 | 2.5 |
| vello_cpu + parley | 3840×2160, solido | 23.3 | 21.3 | 22.3 | 24.1 | 0.0 | 2.3 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 35.3 | 23.6 | 24.9 | 27.6 | 5.1 | 0.8 |
| tiny-skia + cosmic-text | 1920×1080, solido | 12.5 | 13.4 | 19.9 | 26.9 | 0.0 | 1.0 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 138.6 | 85.8 | 97.7 | 103.4 | 11.1 | 2.5 |
| tiny-skia + cosmic-text | 3840×2160, solido | 51.6 | 45.2 | 53.7 | 56.2 | 0.0 | 2.3 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.8 | 2.2 | 3.6% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.5 | 0.7 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.5 | 11.2 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 4.4 | 6.9 | 3.2% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 0.9 | 1.1 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 18.0 | 19.5 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.4 | 3.8 | 3.6% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.3 | 9.4 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 10.4 | 11.6 | 3.2% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.3 | 1.7 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 30.2 | 31.9 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (153 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (153 comandi) | 0.03 |
