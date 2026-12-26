# 0002 — Libreria `uefi` per il programma della Fase 1

- **Stato:** Approvata
- **Data:** 2026-12-26
- **Approvata da:** responsabile del progetto
- **Riferimenti:** DO, cap. 2 e cap. 6 (Fase 1); specifica, cap. 10

## Contesto

Il programma UEFI deve scrivere sulla console e spegnere la macchina virtuale usando i servizi del firmware. Servono le definizioni di quelle interfacce in Rust.

## Alternative

- **Libreria `uefi` 0.42.0:** interfacce sicure, compatibile con Rust stabile, mantenuta dal gruppo Rust OSDev, licenza MIT o Apache-2.0. Introduce dipendenze indirette e cambia spesso in modo incompatibile.
- **Definizioni scritte a mano:** nessuna dipendenza, ma più codice `unsafe` da scrivere, verificare e mantenere.
- **Libreria `r-efi`:** solo definizioni di basso livello, senza interfacce sicure. Il codice `unsafe` resterebbe nel progetto.

## Decisione

Si usa `uefi` con versione esatta, senza funzionalità facoltative non necessarie, e solo nel programma UEFI.

## Conseguenze

- Ogni aggiornamento richiede una modifica dedicata e una nuova prova in QEMU.
- Le dipendenze indirette sono registrate nell'[inventario delle licenze](../../LICENSES/README.md). Una di esse, `ucs2`, usa la licenza MPL-2.0: distribuendo il programma va reso disponibile il sorgente di `ucs2`. Il codice NOVA non è coinvolto.
- La libreria è confinata in un solo crate e si può sostituire.
- Bootloader e protocollo di avvio restano aperti: questa scelta non li anticipa.

## Verifica

`cargo nova run` compila il programma con la toolchain fissata e lo avvia in QEMU con OVMF. Il 26 dicembre 2026 nessuna delle dipendenze compariva nell'elenco degli avvisi di [RustSec](https://rustsec.org/packages/).
