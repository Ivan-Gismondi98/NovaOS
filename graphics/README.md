# Grafica di NOVA OS

Codice della grafica, separato dal kernel: questo workspace ha un proprio `Cargo.lock`, così le librerie esterne restano nel servizio grafico e nel prototipo.

| Cartella | Contenuto | Dipendenze esterne |
|---|---|---|
| `nova-theme` | Token tipizzati, preferenze, cambio di tema, verifica del contrasto | Nessuna, `no_std` |
| `nova-window-manager` | Posizione, ordine e focus delle finestre, smistamento dell'input: [documento](../docs/display/finestre.md) | `nova-display-protocol`, `no_std` con `alloc` |
| `nova-interaction` | Clic, pressioni prolungate, gesti e profili: [progetto](../docs/design/NOVA_INTERACTION_ENGINE.md) | Nessuna, `no_std` con `alloc` |
| `nova-ui-core` | Componenti, disposizione, input, scena da disegnare, albero semantico | Nessuna, `no_std` con `alloc` |
| `nova-icons` | Icone approvate, incluse nei programmi | `nova-renderer`; `no_std` con `alloc` |
| `nova-ui` | [Componenti in una finestra](../docs/design/componenti.md): è la libreria delle applicazioni | Le precedenti |
| `nova-ui-test` | Applicazione di prova dei componenti | `nova-ui` |
| `nova-desktop` | [Barra, dock, launcher e menu](../docs/apps/scrivania.md) della sessione | `nova-ui` |
| `nova-desktop-test` | Applicazione, scrivania con guasti e immagini attese per gli scenari `scrivania`, `launcher` e `impostazioni` | `nova-desktop` |
| `nova-setup` | [Installazione](../docs/boot/supporto.md#installazione-guidata) e [riparazione](../docs/boot/supporto.md#riparazione-guidata) guidate, dal supporto | `nova-ui` |
| `nova-file-chooser` | [Finestra di sistema per scegliere un file](../docs/decisions/0205-finestra-per-scegliere-un-file.md) | `nova-ui`, `rusty-files` |
| `nova-assistant` | [NOVA Assistant](../docs/apps/nova-assistant.md), comandi e domande in italiano | `nova-ui`, `nova-settings-index` |
| `rusty-files` | [RustyFiles](../docs/apps/rustyfiles.md), file, copie e Cestino | `nova-ui` |
| `rusty-shot` | [RustyShot](../docs/apps/rustyshot.md), immagini dello schermo | `nova-ui` |
| `rusty-disks` | [RustyDisks](../docs/apps/rustydisks.md), controllo e riparazione dei dischi esterni | `nova-ui` |
| `rusty-security` | [RustySecurity](../docs/apps/rustysecurity.md), protezioni e registro delle operazioni | `nova-ui` |
| `rusty-vault` | [RustyVault](../docs/apps/rustyvault.md), password in un archivio cifrato | `nova-ui`, `nova-password-archive` |
| `rusty-store` | [RustyStore](../docs/apps/rustystore.md), applicazioni e aggiornamenti dagli archivi | `nova-ui`, `nova-repository-client` |
| `rusty-photos` | [RustyPhotos](../docs/apps/rustyphotos.md), fotografie e immagini | `nova-ui`, `nova-pictures` |
| `nova-pictures` | Lettura di immagini JPEG e PNG, poche righe alla volta e già ridotte | `zune-jpeg`, `png` |
| `rusty-monitor` | [RustyMonitor](../docs/apps/rustymonitor.md), processore e memoria di ogni applicazione | `nova-ui` |
| `rusty-terminal` | [RustyTerminal](../docs/apps/rustyterminal.md), finestra dei programmi da riga di comando | `nova-ui`, `nova-terminal-screen` |
| `rusty-settings` | [Impostazioni](../docs/apps/impostazioni.md), prima applicazione del sistema | `nova-ui` |
| `nova-renderer` | Disegno di testo, forme e icone, con il carattere dell'interfaccia | `vello_cpu`, `parley`; `no_std` con `alloc` |
| `nova-input-manager` | Tastiera, puntatore, scorciatoie e gesti: dagli eventi dei dispositivi alle finestre | `nova-input`, `nova-interaction` e `nova-window-manager`, `no_std` con `alloc` |
| `nova-compositor` | Composizione dello schermo: sfondo, cornici, ombre, contenuto delle finestre, puntatore | `zune-jpeg`; `no_std` con `alloc` |
| `nova-graphics-server` | [Servizio grafico](../docs/display/finestre.md) di NOVA OS | Le precedenti |
| `prototype` | Interfaccia di prova, con due gruppi di librerie | Sì |
| `tools/nova-wallpaper` | Generatore degli sfondi | Nessuna |

**Su NOVA OS** il servizio grafico mostra le finestre dei programmi, che si usano con mouse, tastiera e tocco. Il prototipo gira solo nello scenario `grafica`: non apre finestre, riceve eventi dalle prove e scrive immagini. I componenti si usano in una finestra vera nello scenario `componenti`. Barra e dock si provano nello scenario `scrivania`.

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

`cargo nova check` riguarda solo il workspace principale. I controlli di questa cartella sono nel flusso [`grafica.yml`](../.github/workflows/grafica.yml). Il servizio grafico si compila per NOVA OS con lo scenario `finestre`.

## Immagini di riferimento

Le prove confrontano ogni tema con `prototype/tests/riferimenti/`. Dopo una modifica voluta all'aspetto si riscrivono con `NOVA_AGGIORNA_RIFERIMENTI=1 cargo test -p nova-ui-prototype --test desktop` e si guardano prima del commit.

## Modificare un tema

I valori si cambiano in `docs/design/design-system/`, poi si rigenera `nova-theme/src/generated.rs` con `python3 scripts/design/genera_tema.py`, dalla radice del repository.
