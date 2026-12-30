Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 23.1 | 17.2 | 19.2 | 21.1 | 5.5 | 0.8 |
| vello_cpu + parley | 1920×1080, solido | 9.9 | 8.7 | 9.5 | 9.7 | 0.0 | 0.9 |
| vello_cpu + parley | 3840×2160, vetro | 54.4 | 51.8 | 55.4 | 62.7 | 11.3 | 2.4 |
| vello_cpu + parley | 3840×2160, solido | 29.0 | 27.2 | 30.1 | 44.2 | 0.0 | 2.5 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 42.6 | 25.3 | 27.3 | 28.6 | 5.4 | 0.8 |
| tiny-skia + cosmic-text | 1920×1080, solido | 15.7 | 12.1 | 14.4 | 23.2 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 153.0 | 84.8 | 97.0 | 104.1 | 10.4 | 2.5 |
| tiny-skia + cosmic-text | 3840×2160, solido | 54.9 | 47.4 | 51.2 | 51.7 | 0.0 | 2.4 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.8 | 1.8 | 3.4% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.1 | 5.5 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 3.9 | 5.3 | 3.0% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.1 | 1.3 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 15.1 | 18.2 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.1 | 3.5 | 3.4% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.5 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 7.7 | 8.2 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 9.0 | 9.6 | 3.0% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.4 | 1.5 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 26.8 | 28.3 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (170 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (170 comandi) | 0.03 |
