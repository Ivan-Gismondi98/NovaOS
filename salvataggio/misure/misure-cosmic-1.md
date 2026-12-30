Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 22.4 | 17.8 | 19.3 | 23.3 | 5.7 | 0.9 |
| vello_cpu + parley | 1920×1080, solido | 10.4 | 8.6 | 9.5 | 9.7 | 0.0 | 0.9 |
| vello_cpu + parley | 3840×2160, vetro | 59.7 | 52.5 | 55.8 | 58.4 | 11.4 | 2.7 |
| vello_cpu + parley | 3840×2160, solido | 31.1 | 28.1 | 30.5 | 31.6 | 0.0 | 2.6 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 39.8 | 26.8 | 30.1 | 30.9 | 5.6 | 1.0 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.6 | 12.1 | 14.6 | 14.8 | 0.0 | 0.6 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 148.3 | 85.6 | 100.3 | 113.0 | 10.7 | 2.3 |
| tiny-skia + cosmic-text | 3840×2160, solido | 49.9 | 50.6 | 65.7 | 70.3 | 0.0 | 2.5 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.8 | 2.0 | 3.4% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.6 | 0.7 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.1 | 5.8 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 3.6 | 4.1 | 3.0% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.0 | 1.1 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 16.6 | 20.6 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.6 | 5.2 | 3.4% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.6 | 0.8 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 9.8 | 10.8 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 10.5 | 13.2 | 3.0% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.5 | 1.7 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 29.8 | 31.7 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (170 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (170 comandi) | 0.03 |
