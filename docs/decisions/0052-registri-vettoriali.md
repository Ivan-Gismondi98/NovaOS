# 0052 — Registri vettoriali nei programmi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** il responsabile del progetto, come tappa 12.1 del piano della Fase 12; i dettagli da Claude, con le opzioni consigliate
- **Riferimenti:** specifica, Fase 12; decisioni [0009](0009-processi-e-chiamate.md) e [0020](0020-thread-dei-programmi.md)

> AVX è ora permesso sui processori che non espongono i dati di altri: decisione [0129](0129-istruzioni-avx.md).

## Contesto

Il disegno sul processore richiede calcoli vettoriali. Finora erano spenti nei programmi, perché il kernel non ne salvava i registri.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Istruzioni disponibili | x87, MMX e SSE, fino a SSE4.2 | Ogni processore a 64 bit ha SSE2; i registri occupano 512 byte, uguali per tutti |
| AVX e successive | Vietate | Richiedono un'area che cambia con il processore. Si valuteranno con misure del disegno |
| Quando salvare | Subito, a ogni passaggio tra due programmi | Rimandare al primo uso ha permesso, su alcuni processori, di leggere i registri di altri (CVE-2018-3665) |
| Thread del kernel | Nessun salvataggio proprio | Il kernel non usa quei registri |
| Nuovo programma o thread | Registri azzerati | Vi resterebbero i dati dell'ultimo programma |
| Programmi con la libreria standard | Compilati per usare i registri | Calcoli molto più veloci |
| Driver e servizi | Compilati come prima, senza | Non ne hanno bisogno |

## Alternative

- **Salvare solo se il programma li ha usati:** risparmia poco, perché il compilatore usa SSE quasi ovunque, e serve un controllo in più.
- **Subito anche AVX:** raddoppia la larghezza dei calcoli, ma va deciso con misure e con le opzioni di QEMU senza KVM.

## Conseguenze

- 128 KiB di memoria del kernel per i 256 thread possibili.
- Un errore di calcolo termina il programma solo se è stato lui a chiedere di segnalarlo.

## Verifica

Scenario `isolamento`: più programmi che processori riempiono i registri di valori diversi e controllano di ritrovarli; la prova fallisce se si toglie il salvataggio o l'azzeramento. Scenario `std`: calcoli in virgola mobile in otto thread, con risultati identici a quelli di uno solo.

L'errore SSE (#XM) non è provato: QEMU senza KVM non lo segnala. Quello x87 (#MF) sì.
