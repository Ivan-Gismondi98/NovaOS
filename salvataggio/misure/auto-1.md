Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 23.9 | 15.2 | 16.7 | 18.5 | 5.2 | 0.6 |
| vello_cpu + parley | 1920×1080, solido | 9.3 | 7.4 | 8.3 | 8.8 | 0.0 | 0.5 |
| vello_cpu + parley | 3840×2160, vetro | 55.8 | 47.6 | 50.5 | 76.0 | 10.7 | 2.2 |
| vello_cpu + parley | 3840×2160, solido | 27.2 | 24.8 | 25.7 | 27.5 | 0.0 | 2.2 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 39.3 | 24.1 | 26.5 | 34.8 | 5.1 | 0.6 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.8 | 11.8 | 12.3 | 12.7 | 0.0 | 0.6 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 150.2 | 84.9 | 89.7 | 92.4 | 10.4 | 2.2 |
| tiny-skia + cosmic-text | 3840×2160, solido | 49.7 | 46.7 | 50.2 | 59.6 | 0.0 | 2.1 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.8 | 2.5 | 3.4% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.6 | 0.6 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.2 | 5.6 | 24.3% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 3.7 | 3.8 | 3.0% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.1 | 1.2 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 14.9 | 15.8 | 24.1% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.1 | 3.3 | 3.4% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.8 | 9.5 | 24.3% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 9.0 | 9.8 | 3.0% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.4 | 1.5 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 29.7 | 31.3 | 24.1% |

Costo della trasparenza mentre si sposta una finestra, mediane.

| Tema | Schermo | Senza | Con | Differenza |
|---|---|---:|---:|---:|
| NOVA Pure | 1920×1080 | 2.4 | 5.2 | 2.8 |
| NOVA Pure | 3840×2160 | 7.7 | 15.0 | 7.3 |
| NOVA Cosmic | 1920×1080 | 2.5 | 5.5 | 3.0 |
| NOVA Cosmic | 3840×2160 | 8.2 | 15.8 | 7.6 |
| NOVA Deep Blue | 1920×1080 | 2.5 | 5.6 | 3.1 |
| NOVA Deep Blue | 3840×2160 | 8.1 | 15.8 | 7.7 |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (177 comandi) | 0.04 |
| tiny-skia + cosmic-text | Disposizione e scena (177 comandi) | 0.04 |
