# 0291 — Chiavetta avviabile dai computer senza UEFI

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 29 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0003](0003-limine.md), [0160](0160-avvio-da-chiavetta.md) e [0164](0164-creazione-della-chiavetta.md)

## Contesto

I computer fino al 2011 circa hanno spesso solo il firmware tradizionale, chiamato BIOS, che non legge la partizione EFI ed esegue il primo settore del disco. La chiavetta di NOVA OS lì non partiva.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programma di avvio | Limine, nella stessa versione già usata | Resta il loader predefinito e consegna al kernel gli stessi dati |
| Chiavetta | Una sola per entrambi i tipi di computer | Non serve sapere in anticipo quale firmware c'è |
| Posizione | Primo settore e spazio vuoto prima della prima partizione; `limine-bios.sys` nella partizione di avvio | Nessuna partizione nuova. La tabella delle partizioni non cambia |
| Scrittura | In Rust, in `tools/nova-dev/src/limine.rs` | Il programma di Limine che lo fa è in C e andrebbe compilato |
| Integrità | Impronte SHA-256 fissate, come per la versione UEFI | |
| Computer senza PCI Express | Il kernel raggiunge i dispositivi attraverso le porte `0xCF8` e `0xCFC` | Il firmware di quei computer non indica l'area di memoria che il kernel usa negli altri |

## Alternative

- **Chiedere un computer con UEFI.** Escluderebbe quelli per cui la chiavetta è più utile.
- **Una seconda immagine.** Raddoppierebbe creazione e prove.

## Conseguenze

- Riguarda solo la chiavetta creata da `cargo nova usb`. L'installazione sul disco è nella decisione [0362](0362-installazione-senza-uefi.md).
- Senza UEFI non c'è `nova-boot-selector`: parte sempre la prima versione del sistema. Un aggiornamento installato nel secondo posto non viene avviato.
- Limine per BIOS contiene un decodificatore di immagini derivato da codice CC-BY-3.0. Le immagini non vengono distribuite; prima di farlo vanno inclusi i suoi avvisi.
- Il processore deve comunque essere a 64 bit.

## Verifica

Prove di `tools/nova-dev/src/limine.rs`. Lo scenario `portatile-bios` ripete `portatile` in un computer del 2008: firmware SeaBIOS, nessuna porta PCI Express, processore Core 2 Duo senza `RDRAND`, controller USB 2.0 e rete Realtek 8139C+. Mai provato su un computer fisico.
