# 0296 — Kernel su ARM64

- **Stato:** Da rivedere: scelta con la delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; [loader](0003-limine.md), [memoria](0005-memoria.md), [decisione 0297](0297-memoria-e-processori-su-arm64.md)

## Contesto

La Fase 18 chiede NOVA OS su ARM64. Il kernel usava già solo i nomi esportati da `nova-hal`, ma esisteva soltanto la parte x86-64. **Lo stato della Fase 18 resta «non iniziata»:** cambiarlo spetta al responsabile del progetto, anche se due voci sono provate in QEMU.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Un programma ARM64 a parte, dimostrativo | Rapido | Non prova il kernel, da buttare |
| Copiare la HAL e adattarla | Nessun rischio per x86-64 | Due algoritmi delle tabelle di pagina da correggere due volte |
| **Stesso kernel, un modulo per architettura e parti comuni separate** | Le prove valgono per entrambe | Ha richiesto di dividere il codice di x86-64 |

Per il target:

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| `aarch64-unknown-none` | Nome più comune | La libreria `core` già compilata usa i registri vettoriali, che il kernel non salva |
| **`aarch64-unknown-none-softfloat`** | Come `x86_64-unknown-none`, nessun registro vettoriale nel kernel | Nessuno per un kernel |

## Decisione

- **Un solo elenco di funzioni** in `nova-hal`. Ciò che manca ad ARM64 sta in un solo file, `missing.rs`, e risponde «assente» oppure ferma il kernel dicendo che cosa manca.
- **Un solo algoritmo per le tabelle di pagina**, con un formato per architettura.
- **Limine 12.11.3**, lo stesso archivio già fissato: contiene `BOOTAA64.EFI`, la cui impronta SHA-256 è ora controllata come le altre.
- **Porta seriale a un indirizzo fisso**, quello della macchina `virt`. Serve prima delle tabelle ACPI. Il kernel controlla gli identificativi del dispositivo e, se non corrispondono, non scrive.
- **Esito delle prove con le chiamate all'emulatore** (*semihosting*), attive solo nelle prove richieste con `prova=`.

## Conseguenze

Il codice comune di x86-64 è cambiato nella forma, non nel comportamento: gli scenari principali sono stati ripetuti. Le [parti mancanti](../kernel/arm64.md#limiti-attuali) sono voci nuove della Fase 18.

Servono due pacchetti di Ubuntu in più, usati solo dalle prove. Senza, `cargo nova scenarios` tralascia gli scenari ARM64 e lo scrive.

## Verifica

`cargo nova check` esegue clippy anche per ARM64 e le prove delle tabelle di pagina nei due formati. Gli scenari `arm64-avvio`, `arm64-dati`, `arm64-panic` e quelli delle eccezioni avviano il kernel in QEMU.
