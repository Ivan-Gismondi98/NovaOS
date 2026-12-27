# 0003 — Limine come loader iniziale

- **Stato:** Approvata; superata dalla [0182](0182-caricatore-in-rust.md), da rivedere. Limine resta solo per confronto
- **Data:** 2026-12-26
- **Approvata da:** responsabile del progetto
- **Riferimenti:** specifica, cap. 10; REV15, cap. 2; DO, cap. 6 (Fase 2) e cap. 8

## Contesto

Il cap. 10 chiede di partire da una soluzione di avvio esistente e di rimandare NOVA Boot Manager. Serve un loader che porti il kernel in memoria da UEFI, con Rust stabile.

## Alternative

- **Limine:** maturo, licenza BSD-2-Clause, supporta x86-64 e ARM64. È scritto soprattutto in C.
- **Loader NOVA minimo in Rust:** rispetta fin da subito la regola sui programmi in Rust, ma richiede di gestire lettura del kernel, tabelle di pagina e uscita dal firmware. Si discosta dal cap. 10.
- **Libreria `bootloader` 0.11:** in Rust, MIT o Apache-2.0, ma richiede Rust nightly.

## Decisione

Si usa Limine 12.11.3, solo per l'avvio. È un'eccezione temporanea alla regola "ogni programma del progetto in Rust", valida fino a NOVA Boot Manager.

Si è preferita la 12.11.3, del 28 novembre 2026, alla 12.12.0 uscita dieci giorni prima della scelta, che cambia la gestione della memoria del firmware.

Le strutture del protocollo Limine sono scritte in `kernel/nova-kernel/src/limine.rs` a partire dalla specifica ufficiale. La libreria `limine` 0.6.5 non è utilizzabile, perché richiede una funzione instabile di Rust (`ptr_metadata`).

## Provenienza e integrità

- Fonte: [rilasci ufficiali](https://github.com/Limine-Bootloader/Limine/releases) su GitHub.
- L'archivio è firmato con la chiave `05D29860D0A0668AAEFB9D691F3C021BECA23821`, indicata nella pagina del rilascio. La firma è stata controllata il 26 dicembre 2026 ed è valida. La chiave è stata ottenuta da `keyserver.ubuntu.com`: l'identità di chi la possiede non è stata verificata in altro modo.
- Versione e impronte SHA-256 dell'archivio e di `BOOTX64.EFI` sono fissate in `tools/nova-dev/src/limine.rs`. Lo strumento scarica il file in `target/nova/`, ne controlla l'impronta a ogni uso e si ferma se non corrisponde.
- Il binario non è nel repository e non è stato ricompilato dai sorgenti.
- Una ricerca sul web non ha trovato avvisi di sicurezza su Limine. Non equivale a un audit.

## Conseguenze

- La prima creazione di un'immagine richiede la rete.
- Il kernel conosce Limine in un solo modulo, che traduce i dati nel [protocollo NOVA](0004-protocollo-di-avvio.md). Cambiare loader non richiede di riscrivere il resto.
- Distribuire un'immagine richiederà di includere gli avvisi di licenza di Limine e dei suoi componenti: vedere l'[inventario](../../LICENSES/README.md).
- Secure Boot e firma delle immagini restano fuori da questa scelta.

## Aggiornare Limine

1. Scaricare `limine-binary.tar.gz` e il file `.sig` del rilascio.
2. Controllare la firma con `gpg --verify` e la chiave indicata sopra.
3. Aggiornare versione e impronte in `tools/nova-dev/src/limine.rs` e l'inventario delle licenze.
4. Rileggere le modifiche del protocollo ed eseguire `cargo nova scenarios --limine`.

## Verifica

`cargo nova scenarios --limine` avvia il kernel in QEMU tramite Limine. Un file alterato viene scaricato di nuovo; un archivio con impronta diversa ferma il comando.
