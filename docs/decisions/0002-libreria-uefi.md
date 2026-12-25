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
- Le dipendenze indirette vanno verificate e registrate nell'[inventario delle licenze](../../LICENSES/README.md).
- La libreria è confinata in un solo crate e si può sostituire.
- Bootloader e protocollo di avvio restano aperti: questa scelta non li anticipa.

## Verifica

Il programma si compila con la toolchain fissata e si avvia in QEMU con OVMF.
