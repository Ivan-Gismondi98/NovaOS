# Contribuire a NOVA OS

Queste convenzioni valgono per chiunque lavori nel repository, compresi gli agenti AI, che seguono anche [CLAUDE.md](CLAUDE.md).

La licenza non è ancora stata scelta: per ora il progetto non accetta contributi esterni.

## Prima di iniziare

1. Consultare i capitoli pertinenti della specifica e il [registro delle decisioni](docs/decisions/README.md).
2. Descrivere obiettivo, file coinvolti e criteri di verifica.
3. Attendere l'approvazione per modifiche sostanziali o decisioni architetturali.

## Branch

- `main` resta sempre compilabile e riceve modifiche tramite pull request.
- Ogni branch affronta un solo obiettivo e ha un nome descrittivo, per esempio `docs/registro-decisioni`.
- La cronologia di `main` non si riscrive.

## Commit

Si usa il formato [Conventional Commits](https://www.conventionalcommits.org/), con descrizione in italiano:

```text
tipo(ambito): descrizione breve

Motivo della modifica, quando non è evidente.
```

| Tipo | Uso |
|---|---|
| `feat` | Nuova funzionalità |
| `fix` | Correzione |
| `docs` | Documentazione |
| `test` | Test |
| `refactor` | Riorganizzazione senza cambi di comportamento |
| `perf` | Prestazioni, con misure a supporto |
| `build` | Toolchain, dipendenze e build |
| `ci` | Controlli automatici |
| `chore` | Manutenzione |

- L'ambito è facoltativo e indica il componente, per esempio `docs(decisioni)`.
- La descrizione è breve, inizia in minuscolo e non termina con il punto.
- Una modifica incompatibile usa `!` dopo il tipo e una nota `BREAKING CHANGE:`.
- Ogni commit contiene una sola modifica logica.

## Pull request

La descrizione indica:

- obiettivo e file principali;
- comandi eseguiti e risultati reali;
- dipendenze aggiunte e relative licenze;
- limiti, parti provvisorie e punti aperti.

Prima dell'integrazione:

- `cargo nova check` e gli scenari passano in locale, senza disattivare test. I controlli di GitHub partono solo a mano;
- documentazione, registro e inventario delle licenze sono aggiornati;
- il responsabile del progetto ha approvato la modifica.

Tutti i comandi sono descritti in [Build e test](docs/development/build-e-test.md).
