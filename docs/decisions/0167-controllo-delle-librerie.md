# 0167 — Controllo delle librerie esterne

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, REV11, cap. 3; [inventario delle licenze](../../LICENSES/README.md)

## Contesto

NOVA OS usa circa 300 librerie scritte da altri. L'inventario era tenuto a mano, e nessuno controllava se una avesse una vulnerabilità nota.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Strumento | **`cargo-deny`** | Molto usato, scritto in Rust, controlla insieme vulnerabilità, licenze e provenienza |
| | `cargo-audit` | Solo vulnerabilità |
| | Un controllo nostro | Andrebbe mantenuto, e un errore passerebbe inosservato |
| Quando | **Comando a parte, `cargo nova dependencies`** | Serve la rete, e l'elenco delle vulnerabilità cambia anche se il codice non cambia |
| | Dentro `cargo nova check` | Un controllo riuscito ieri potrebbe fallire oggi senza modifiche |
| Inventario | **Verificato da `cargo nova check`** | Non serve la rete, e una libreria nuova non può entrare senza essere registrata |

## Decisione

Le regole sono in `deny.toml`. Una licenza non prevista, una vulnerabilità nota, una versione ritirata o una provenienza diversa da crates.io fanno fallire il comando. Va eseguito prima di una distribuzione e quando cambia una libreria.

## Conseguenze

- `cargo-deny` va installato solo da chi esegue il comando.
- Le librerie modificate in `third_party/` non sono riconosciute: per loro l'elenco va letto a mano.

## Verifica

Il 27 dicembre 2026 nessuna libreria ha vulnerabilità note, comprese quelle in `third_party/`. Il comando fallisce con una versione vulnerabile di prova e se si toglie una licenza dall'elenco.
