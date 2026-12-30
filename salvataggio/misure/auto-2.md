Tempi in millisecondi, 60 campioni per riga, un solo thread.

| Librerie | Caso | Primo | Mediana | 95° | 99° | Sfocatura | Copia sfondo |
|---|---|---:|---:|---:|---:|---:|---:|
| vello_cpu + parley | 1920×1080, vetro | 19.2 | 15.3 | 15.9 | 16.4 | 5.1 | 0.6 |
| vello_cpu + parley | 1920×1080, solido | 9.2 | 7.4 | 7.9 | 8.8 | 0.0 | 0.4 |
| vello_cpu + parley | 3840×2160, vetro | 51.2 | 46.1 | 48.6 | 50.8 | 10.6 | 2.1 |
| vello_cpu + parley | 3840×2160, solido | 26.8 | 24.7 | 25.3 | 26.2 | 0.0 | 2.1 |
| tiny-skia + cosmic-text | 1920×1080, vetro | 46.2 | 24.3 | 25.0 | 34.6 | 5.2 | 0.7 |
| tiny-skia + cosmic-text | 1920×1080, solido | 13.8 | 11.8 | 12.2 | 12.6 | 0.0 | 0.6 |
| tiny-skia + cosmic-text | 3840×2160, vetro | 148.7 | 84.7 | 88.5 | 92.5 | 10.4 | 2.3 |
| tiny-skia + cosmic-text | 3840×2160, solido | 49.4 | 46.6 | 50.2 | 53.9 | 0.0 | 2.2 |

Ridisegno parziale, con il vetro.

| Librerie | Schermo | Interazione | Mediana | 95° | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| vello_cpu + parley | 1920×1080 | Puntatore su un riquadro | 1.8 | 1.9 | 3.4% |
| vello_cpu + parley | 1920×1080 | Focus sul menu | 0.6 | 0.6 | 1.0% |
| vello_cpu + parley | 1920×1080 | Spostamento di una finestra | 5.2 | 5.5 | 24.3% |
| vello_cpu + parley | 3840×2160 | Puntatore su un riquadro | 3.7 | 3.9 | 3.0% |
| vello_cpu + parley | 3840×2160 | Focus sul menu | 1.1 | 1.2 | 1.0% |
| vello_cpu + parley | 3840×2160 | Spostamento di una finestra | 14.9 | 15.6 | 24.1% |
| tiny-skia + cosmic-text | 1920×1080 | Puntatore su un riquadro | 3.1 | 3.2 | 3.4% |
| tiny-skia + cosmic-text | 1920×1080 | Focus sul menu | 0.5 | 0.6 | 1.0% |
| tiny-skia + cosmic-text | 1920×1080 | Spostamento di una finestra | 8.8 | 9.2 | 24.3% |
| tiny-skia + cosmic-text | 3840×2160 | Puntatore su un riquadro | 9.2 | 9.5 | 3.0% |
| tiny-skia + cosmic-text | 3840×2160 | Focus sul menu | 1.4 | 1.5 | 1.0% |
| tiny-skia + cosmic-text | 3840×2160 | Spostamento di una finestra | 29.6 | 30.1 | 24.1% |

Costo della trasparenza mentre si sposta una finestra, mediane.

| Tema | Schermo | Senza | Con | Differenza |
|---|---|---:|---:|---:|
| NOVA Pure | 1920×1080 | 2.4 | 5.3 | 2.9 |
| NOVA Pure | 3840×2160 | 7.6 | 14.9 | 7.2 |
| NOVA Cosmic | 1920×1080 | 2.5 | 5.4 | 2.9 |
| NOVA Cosmic | 3840×2160 | 7.9 | 15.2 | 7.3 |
| NOVA Deep Blue | 1920×1080 | 2.5 | 5.5 | 3.0 |
| NOVA Deep Blue | 3840×2160 | 7.7 | 15.2 | 7.5 |

| Librerie | Operazione | Mediana |
|---|---|---:|
| vello_cpu + parley | Disposizione e scena (177 comandi) | 0.04 |
| tiny-skia + cosmic-text | Disposizione e scena (177 comandi) | 0.04 |
