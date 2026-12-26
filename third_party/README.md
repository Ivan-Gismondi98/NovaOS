# Componenti di terze parti modificati

Qui si conservano solo le librerie che NOVA OS ha dovuto correggere o adattare. Le altre arrivano da crates.io, senza modifiche. Licenze e fonti sono nell'[inventario](../LICENSES/README.md).

| Componente | Versione | Origine | Modifiche |
|---|---|---|---|
| `rsext4` | 0.9.2 | [crates.io](https://crates.io/crates/rsext4/0.9.2), Apache-2.0 | [`rsext4-0001`](patches/rsext4-0001-conteggio-blocchi-cartelle.patch); tolti esempi e test, che non servono alla compilazione |
| Libreria standard di Rust | 1.100.1 | Componente `rust-src` della toolchain, MIT OR Apache-2.0 | [Supporto di NOVA OS](rust-std/README.md); nel repository ci sono solo le modifiche |

## `rsext4-0001`: conteggio dei blocchi delle cartelle

Quando una cartella con indice cresce, `append_directory_block` calcola il nuovo numero di blocchi prima di aggiornare l'albero delle estensioni e lo scrive dopo. I blocchi che l'albero aggiunge nel frattempo non vengono contati e `e2fsck` segnala un errore. I dati restano leggibili.

La correzione scrive il conteggio prima dell'aggiornamento, come fa già l'altra funzione che allunga le cartelle, in `dir/insert.rs`. Senza, la prova `large_directories_are_listed_completely` fallisce.

Il difetto non è ancora stato segnalato agli autori: è un messaggio verso l'esterno e lo decide il responsabile del progetto.

## Aggiornare un componente

1. Copiare `src`, `Cargo.toml`, licenza, README e registro delle modifiche della nuova versione.
2. Applicare le correzioni in `patches/` ancora necessarie: `patch -p1 < ../patches/<file>` dalla cartella del componente.
3. Eseguire `cargo nova check`.
4. Se non serve più nessuna correzione, eliminare la copia e la voce in `[patch.crates-io]`.
