# Librerie grafiche: confronto per G-07

**Stato: gruppo A approvato da Il Señor il 26 dicembre 2026.** Funziona anche su NOVA OS, per ora in una prova. Prove eseguite il 26 dicembre 2026 con Rust 1.100.1.

## Domanda

Quali librerie usare per il renderer software e per il testo, prima che esista un driver grafico con accelerazione. Il renderer con `wgpu` indicato dalla specifica (cap. 17) resta una scelta separata e successiva.

## Metodo

`nova-ui-core` produce una scena: rettangoli, bordi, ombre, vetro, icone e testi. Lo stesso desktop di 170 operazioni è stato disegnato da entrambi i gruppi. La sfocatura del vetro è scritta da NOVA ed è comune ai due. Le icone SVG sono convertite da `resvg`, anch'esso comune.

- **A:** `vello_cpu` 0.5.0 e `parley` 0.14.0.
- **B:** `tiny-skia` 0.12.0 e `cosmic-text` 0.19.0.

## Aspetto

Sulle immagini di riferimento, con un fondo a fasce, la differenza media fra A e B è fra 0,2 e 0,5 livelli su 255, e meno dello 0,1% dei pixel si discosta in modo evidente. **La qualità visiva non decide la scelta.**

## Tempi

Ridisegno completo dello schermo in NOVA Cosmic, un solo thread, 60 campioni, Xeon a 2,1 GHz in un container. Millisecondi.

| Librerie | Caso | Primo disegno | Mediana | 95° percentile | Di cui sfocatura |
|---|---|---:|---:|---:|---:|
| A | 1920×1080, vetro | 27,1 | 21,4 | 22,4 | 6,6 |
| A | 1920×1080, solido | 14,6 | 11,5 | 12,1 | 0,0 |
| A | 3840×2160, vetro | 84,2 | 67,8 | 70,9 | 14,1 |
| A | 3840×2160, solido | 49,0 | 43,4 | 45,0 | 0,0 |
| B | 1920×1080, vetro | 55,7 | 32,3 | 34,4 | 6,7 |
| B | 1920×1080, solido | 18,4 | 16,0 | 16,9 | 0,0 |
| B | 3840×2160, vetro | 190,1 | 115,4 | 119,6 | 14,7 |
| B | 3840×2160, solido | 69,3 | 63,0 | 65,7 | 0,0 |

I ritagli di B usano una maschera grande quanto lo schermo: è il modo più semplice, e una versione rifinita potrebbe ridurre il distacco. La disposizione dei componenti richiede 0,03 ms.

### Ridisegno parziale

A 60 Hz un fotogramma dura 16,7 ms, quindi ridisegnare ogni volta tutto lo schermo con il vetro non è sostenibile. Il prototipo confronta la nuova scena con la precedente e ridisegna solo le zone cambiate, più quelle che il vetro sfoca intorno. Un test verifica che il risultato coincida con il ridisegno completo.

| Librerie | Schermo | Interazione | Mediana | 95° percentile | Pixel ridisegnati |
|---|---|---|---:|---:|---:|
| A | 1920×1080 | Puntatore su un riquadro | 2,5 | 2,7 | 3,4% |
| A | 1920×1080 | Focus sul menu | 0,7 | 0,8 | 1,0% |
| A | 1920×1080 | Spostamento di una finestra | 7,3 | 7,9 | 23,6% |
| A | 3840×2160 | Puntatore su un riquadro | 5,2 | 5,6 | 3,0% |
| A | 3840×2160 | Focus sul menu | 1,5 | 1,7 | 1,0% |
| A | 3840×2160 | Spostamento di una finestra | 21,0 | 22,1 | 23,3% |
| B | 1920×1080 | Puntatore su un riquadro | 4,4 | 4,7 | 3,4% |
| B | 1920×1080 | Focus sul menu | 0,7 | 0,8 | 1,0% |
| B | 1920×1080 | Spostamento di una finestra | 11,0 | 11,6 | 23,6% |
| B | 3840×2160 | Puntatore su un riquadro | 12,5 | 13,5 | 3,0% |
| B | 3840×2160 | Focus sul menu | 1,9 | 2,1 | 1,0% |
| B | 3840×2160 | Spostamento di una finestra | 37,1 | 38,9 | 23,3% |

Con il gruppo A il vetro resta fluido a 1920×1080 anche mentre si sposta una finestra. In 4K lo spostamento supera ancora il limite. Per questo la modalità Auto accende la trasparenza solo dove la misura lo consente: [regola](NOVA_DESIGN_SYSTEM.md#materiali-e-trasparenza).

La sfocatura è stata accelerata in due modi: somma per righe intere e quadrati di 8 pixel per gli sfocati più ampi. A 1920×1080 è passata da 12,7 a 6,6 ms, in 4K da 52 a 14 ms.

### Su GhismoPC

Spostamento di una finestra con il gruppo A, in WSL, nei tre temi. Millisecondi; il limite per 60 immagini al secondo è 16,7.

| Schermo e materiale | Mediana | 95° percentile |
|---|---|---|
| 1920×1080, vetro | 4,9-6,4 | 5,5-11,2 |
| 1920×1080, solido | 2,5 | 2,8-3,0 |
| 3840×2160, vetro | 15,1-18,0 | 16,4-20,6 |
| 3840×2160, solido | 8,3-8,8 | 9,4-10,0 |

Il vetro costa circa 2,5-4 ms in più a 1920×1080 e 6,5-10 ms in 4K, dove è al limite. Con questi tempi Auto la accenderebbe a 1920×1080 e la terrebbe spenta in 4K. Sono tempi di disegno, perché il prototipo non apre finestre e la fluidità a schermo non è stata osservata. Tutti i 41 test sono riusciti e le immagini di riferimento coincidono. Gli altri temi e il solido in movimento sono stati misurati con una modifica temporanea; ora il comando `misure` li confronta in tutti i temi.

### Su NOVA OS

Lo scenario `grafica` disegna una schermata 1920×1080 per tema, con la trasparenza, dentro NOVA OS in QEMU. **Le tre immagini coincidono byte per byte con quelle di Linux.** Millisecondi, con tre disegni contemporanei e le sole istruzioni SSE2:

| Sistema | Sfondo dal JPEG | Primo disegno | Secondo disegno |
|---|---:|---:|---:|
| NOVA OS, QEMU senza accelerazione | 2473-3120 | 3731-4021 | 620-815 |
| Linux, stesso computer | 135-166 | 24-36 | 21-23 |

I tempi di NOVA OS misurano soprattutto l'emulatore, che traduce ogni istruzione: non dicono quanto sarà fluido. Serve una misura con KVM. Il primo disegno comprende la conversione delle icone SVG.

## Integrazione

| Aspetto | A: `vello_cpu`, `parley` | B: `tiny-skia`, `cosmic-text` |
|---|---|---|
| Licenze dirette | Apache-2.0 o MIT | BSD-3-Clause; MIT o Apache-2.0 |
| Crate collegati, in totale | 68 | 61 |
| `unsafe` nel codice proprio | Vietato in `vello_cpu`; 2 occorrenze in `parley` | 152 occorrenze in `tiny-skia`; 1 in `cosmic-text` |
| Compilazione `no_std` su un target con virgola mobile hardware | Riuscita per `vello_cpu`; `parley` compila anche sui target sotto | Riuscita |
| Compilazione per `x86_64-unknown-none` e `x86_64-unknown-uefi` | **`vello_cpu` fallisce**: errore interno di LLVM | Riuscita per entrambi |
| Noto Sans a 87,5% dal file variabile | Sì | **No**: `cosmic-text` applica solo il peso; serve un file con larghezza fissata |
| Font del sistema ospite | Si escludono con un'opzione | Si escludono creando a mano l'elenco dei font |
| Evoluzione | API giovane, in rapido cambiamento | Più stabile |

I due target che falliscono non usano i registri SIMD. L'errore non riguarda le applicazioni di NOVA, che avranno un target con virgola mobile hardware (Fase 8), ma esclude `vello_cpu` da kernel e programmi UEFI, dove comunque non serve. Le occorrenze di `unsafe` sono un conteggio nel testo e non un giudizio di sicurezza.

## Scelta

**Gruppo A**, per tre motivi: è circa il 30-40% più veloce, vieta `unsafe` nel renderer e usa direttamente il carattere approvato. Condizioni:

1. Versioni fissate e accesso solo attraverso la scena di `nova-ui-core`: cambiare libreria non tocca componenti e applicazioni.
2. Prova sul target dei programmi NOVA appena disponibile: **riuscita**, vedere sopra.
3. `resvg` resta fuori dal sistema: le icone si convertono in fase di build.

Il gruppo B resta nel prototipo solo per i confronti e si può togliere.

## Limiti delle prove

- Tempi significativi solo in un container Linux e in WSL su GhismoPC; su NOVA OS manca una misura con KVM.
- Un solo thread; le versioni a più thread non sono state provate.
- Testi verificati in caratteri latini, greci, cirillici, ebraici e arabi, anche da destra a sinistra. Cinese, giapponese e coreano sono verificati con i caratteri installati a parte. Gli emoji restano da verificare.
- Memoria usata e consumo di energia non misurati.

Per ripeterle: `cargo run --release -p nova-ui-prototype -- misure` da `graphics/`.
