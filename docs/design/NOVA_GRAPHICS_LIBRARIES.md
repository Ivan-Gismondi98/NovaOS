# Librerie grafiche: confronto per G-07

**Stato: proposta, in attesa della scelta di Il Señor.** Nessuna libreria è adottata. Prove eseguite il 26 dicembre 2026 con Rust 1.100.1.

## Domanda

Quali librerie usare per il renderer software e per il testo, prima che esista un driver grafico con accelerazione. Il renderer con `wgpu` indicato dalla specifica (cap. 17) resta una scelta separata e successiva.

## Metodo

`nova-ui-core` produce una scena: rettangoli, bordi, ombre, vetro, icone e testi. Lo stesso desktop di 165 operazioni è stato disegnato da entrambi i gruppi. La sfocatura del vetro è scritta da NOVA ed è comune ai due. Le icone SVG sono convertite da `resvg`, anch'esso comune.

- **A:** `vello_cpu` 0.5.0 e `parley` 0.14.0.
- **B:** `tiny-skia` 0.12.0 e `cosmic-text` 0.19.0.

## Aspetto

Sulle immagini di riferimento, con un fondo a fasce, la differenza media fra A e B è fra 0,2 e 0,5 livelli su 255, e meno dello 0,1% dei pixel si discosta in modo evidente. **La qualità visiva non decide la scelta.**

## Tempi

Ridisegno completo dello schermo in NOVA Cosmic, un solo thread, 60 campioni, Xeon a 2,1 GHz in un container. Millisecondi.

| Librerie | Caso | Primo disegno | Mediana | 95° percentile | Di cui sfocatura |
|---|---|---:|---:|---:|---:|
| A | 1920×1080, vetro | 33,0 | 26,6 | 28,1 | 12,7 |
| A | 1920×1080, solido | 13,5 | 10,7 | 11,8 | 0 |
| A | 3840×2160, vetro | 118,7 | 106,1 | 112,1 | 52,0 |
| A | 3840×2160, solido | 54,5 | 40,6 | 43,2 | 0 |
| B | 1920×1080, vetro | 66,7 | 37,4 | 39,8 | 12,9 |
| B | 1920×1080, solido | 17,5 | 14,7 | 15,8 | 0 |
| B | 3840×2160, vetro | 272,4 | 148,0 | 153,5 | 52,2 |
| B | 3840×2160, solido | 68,1 | 59,9 | 63,0 | 0 |

A 60 Hz un fotogramma dura 16,7 ms. Ridisegnare tutto lo schermo con il vetro non è quindi sostenibile per le animazioni, con nessuno dei due gruppi. Servono, in quest'ordine: ridisegnare solo le zone cambiate, conservare la sfocatura finché lo sfondo non cambia, usare più thread. Nessuna delle tre è scritta. Con il materiale solido il ridisegno completo a 1920×1080 rientra già nel tempo.

I ritagli di B usano una maschera grande quanto lo schermo: è il modo più semplice, e una versione rifinita potrebbe ridurre il distacco. La disposizione dei componenti richiede 0,03 ms.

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

## Proposta

**Gruppo A**, per tre motivi: è circa il 30% più veloce, vieta `unsafe` nel renderer e usa direttamente il carattere approvato. Condizioni:

1. Versioni fissate e accesso solo attraverso la scena di `nova-ui-core`: cambiare libreria non tocca componenti e applicazioni.
2. Prova sul target dei programmi NOVA appena disponibile. Se fallisce, B è già scritto e provato.
3. `resvg` resta fuori dal sistema: le icone si convertono in fase di build.

Fino alla scelta il prototipo mantiene entrambi i gruppi.

## Limiti delle prove

- Eseguite in un container Linux, non su GhismoPC né su NOVA OS.
- Un solo thread; le versioni a più thread non sono state provate.
- Testi solo in caratteri latini: arabo, cinese, emoji e disposizione da destra a sinistra restano da verificare.
- Memoria usata e consumo di energia non misurati.

Per ripeterle: `cargo run --release -p nova-ui-prototype -- misure` da `graphics/`.
