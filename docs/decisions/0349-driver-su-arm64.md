# 0349 — Driver su ARM64

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; [gestore dei dispositivi](0013-gestore-dei-dispositivi.md), [decisione 0348](0348-interrupt-dei-dispositivi-su-arm64.md)

## Contesto

Driver e servizi di NOVA OS sono programmi: con i programmi isolati e gli interrupt dei dispositivi possono girare anche su ARM64. Ogni driver dichiara per quali architetture è compilato, e il gestore dei dispositivi rifiuta gli altri.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Driver separati per ARM64 | Nessun rischio per x86-64 | Due versioni da correggere |
| Tutti i driver dichiarati per ARM64 | Una sola modifica | Dichiarerebbe anche ciò che nessuna prova esegue |
| **Stessi driver, dichiarati solo dove una prova li esegue** | Le prove valgono per entrambe le architetture | I driver restanti vanno aggiunti uno per volta |

## Decisione

- **Lo stesso codice per entrambe le architetture.** Cambiava solo il punto di ingresso dei programmi: ora lo scrive la macro `nova_rt::entry_point!`.
- **Dichiarati per ARM64:** numeri casuali, dischi VirtIO e NVMe, rete, schermo VirtIO, tastiera, mouse e tocco, USB, audio.
- **Non ancora dichiarati:** SATA, schermo del firmware, Wi-Fi e appunti condivisi con il computer ospite.
- **Nessuna eccezione per i dispositivi che non si possono ripristinare.** Senza l'unità che isola la memoria (SMMU) il kernel non li affida a un secondo driver, come su un computer x86-64 senza IOMMU.
- `rsext4` legge un registro che un programma non può usare: la modifica [`rsext4-0012`](../../third_party/README.md) lo evita.

## Conseguenze

Il passo successivo è il programma iniziale, che avvia da solo il sistema. L'isolamento dei dispositivi con SMMU è una voce nuova della Fase 18.

I driver di schede vere sono provati solo con schede emulate.

## Verifica

Quattordici scenari `arm64-*`, uguali a quelli di x86-64, elencati in [Kernel su ARM64](../kernel/arm64.md#driver).
