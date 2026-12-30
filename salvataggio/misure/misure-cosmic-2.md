Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 20.3 | 15.4 | 17.1 | 18.3 | 5.1 | 0.7 |
| vello_cpu + parley | 1920×1080, solido | 9.3 | 8.0 | 8.9 | 9.4 | 0.0 | 0.7 |
| vello_cpu + parley | 3840×2160, vetro | 53.4 | 48.2 | 52.0 | 54.0 | 10.6 | 2.4 |
| vello_cpu + parley | 3840×2160, solido | 28.8 | 27.1 | 34.1 | 45.3 | 0.0 | 2.3 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 40.9 | 25.6 | 27.4 | 28.7 | 5.4 | 0.8 |
| tiny-skia + cosmic-text | 1920×1080, solido | 15.8 | 12.8 | 14.5 | 16.5 | 0.0 | 0.8 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 142.0 | 85.0 | 91.3 | 99.0 | 10.5 | 2.4 |
| tiny-skia + cosmic-text | 3840×2160, solido | 52.8 | 48.1 | 51.7 | 53.6 | 0.0 | 2.2 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.9 | 2.2 | 3.4% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.5 | 0.7 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.1 | 5.8 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 4.2 | 5.0 | 3.0% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.1 | 1.4 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 15.7 | 17.0 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.2 | 3.5 | 3.4% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.2 | 8.8 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 9.3 | 10.5 | 3.0% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.4 | 1.6 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 28.2 | 30.4 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (170 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (170 comandi) | 0.03 |
