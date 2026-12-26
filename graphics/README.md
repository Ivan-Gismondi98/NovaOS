# Grafica di NOVA OS

Codice della grafica, separato dal kernel: questo workspace ha un proprio `Cargo.lock`, così le librerie del prototipo non entrano nei componenti di sistema.

| Cartella | Contenuto | Dipendenze esterne |
|---|---|---|
| `nova-theme` | Token tipizzati, preferenze, cambio di tema, verifica del contrasto | Nessuna, `no_std` |
| `nova-window-manager` | Posizione, ordine e focus delle finestre, smistamento dell'input: [documento](../docs/display/finestre.md) | `nova-display-protocol`, `no_std` con `alloc` |
| `nova-interaction` | Clic, pressioni prolungate, gesti e profili: [progetto](../docs/design/NOVA_INTERACTION_ENGINE.md) | Nessuna, `no_std` con `alloc` |
| `nova-ui-core` | Componenti, disposizione, input, scena da disegnare, albero semantico | Nessuna, `no_std` con `alloc` |
| `prototype` | Renderer di prova, con due gruppi di librerie | Sì, solo qui |
| `tools/nova-wallpaper` | Generatore degli sfondi | Nessuna |

**Su NOVA OS questo codice gira solo in una prova**, lo scenario `grafica`, che disegna tre schermate e le confronta con quelle di Linux. Mostrarle e usarle richiede il servizio grafico e i driver video (Fase 12). Il prototipo non apre finestre: riceve eventi dalle prove e scrive immagini.

## Comandi

Dalla cartella `graphics/`:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run --release -p nova-ui-prototype -- immagini <uscita> [cartella da mostrare]
cargo run --release -p nova-ui-prototype -- interazione <uscita> [cartella da mostrare]
cargo run --release -p nova-ui-prototype -- schermate <uscita>
cargo run --release -p nova-ui-prototype -- misure
cargo run --release -p nova-ui-prototype -- semantica
```

`cargo nova check` riguarda solo il workspace principale. I controlli di questa cartella sono nel flusso [`grafica.yml`](../.github/workflows/grafica.yml).

## Immagini di riferimento

Le prove confrontano ogni tema con `prototype/tests/riferimenti/`. Dopo una modifica voluta all'aspetto si riscrivono con `NOVA_AGGIORNA_RIFERIMENTI=1 cargo test -p nova-ui-prototype --test desktop` e si guardano prima del commit.

## Modificare un tema

I valori si cambiano in `docs/design/design-system/`, poi si rigenera `nova-theme/src/generated.rs` con `python3 scripts/design/genera_tema.py`, dalla radice del repository.
