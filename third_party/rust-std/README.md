# Libreria standard di Rust per NOVA OS

Modifiche ai sorgenti di Rust 1.100.1, distribuiti dal componente `rust-src` della toolchain. La copia completa non è nel repository: `cargo nova` la crea in `target/nova/std`, vi applica queste modifiche e la compila.

| File | Contenuto |
|---|---|
| `nova.patch` | Poche righe nei file esistenti, che indicano il codice da usare quando il sistema è `nova` |
| `files/` | File nuovi, con la parte propria di NOVA OS |

I file nuovi seguono la struttura di quelli originali; `process/nova.rs` deriva da `process/unsupported.rs`. Licenza dei sorgenti di Rust: MIT OR Apache-2.0.

Che cosa funziona e che cosa manca è in [Libreria standard](../../docs/development/libreria-standard.md).

## Aggiornare Rust

1. Cambiare la versione come descritto in [Build e test](../../docs/development/build-e-test.md#aggiornare-la-toolchain).
2. Eseguire `cargo nova run --scenario std`. Se `nova.patch` non si applica più, copiare i nuovi sorgenti in una cartella temporanea, ripetervi le modifiche e rigenerare il file con `git diff`.
3. Confrontare le funzioni richieste dai file `unsupported.rs` della nuova versione con quelle in `files/`.
