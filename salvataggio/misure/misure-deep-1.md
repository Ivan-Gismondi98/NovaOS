Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 20.9 | 16.0 | 17.8 | 18.6 | 5.4 | 0.8 |
| vello_cpu + parley | 1920×1080, solido | 8.7 | 7.2 | 7.8 | 8.3 | 0.0 | 0.7 |
| vello_cpu + parley | 3840×2160, vetro | 55.6 | 45.0 | 50.5 | 58.2 | 10.5 | 2.4 |
| vello_cpu + parley | 3840×2160, solido | 26.4 | 23.9 | 25.5 | 27.2 | 0.0 | 2.3 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 37.9 | 24.0 | 26.3 | 34.2 | 5.0 | 0.7 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.5 | 11.6 | 14.1 | 22.2 | 0.0 | 0.7 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 139.9 | 84.2 | 91.3 | 110.9 | 10.2 | 2.4 |
| tiny-skia + cosmic-text | 3840×2160, solido | 59.0 | 46.9 | 53.9 | 60.9 | 0.0 | 2.3 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 2.0 | 2.2 | 4.3% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.4 | 7.0 | 23.6% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 4.5 | 4.8 | 3.9% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 0.9 | 1.1 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 16.4 | 19.3 | 23.3% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 4.2 | 5.3 | 4.3% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.6 | 9.4 | 23.6% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 12.0 | 13.4 | 3.9% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.3 | 1.4 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 28.9 | 30.8 | 23.3% |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (157 comandi) | 0.03 |
| tiny-skia + cosmic-text | Disposizione e scena (157 comandi) | 0.03 |
