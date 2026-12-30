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
- limiti, parti provvisorie e punti aperti;
- area del README e voci di avanzamento aggiornate.

Prima dell'integrazione:

- `cargo nova check` e gli scenari passano in locale, senza disattivare test. I controlli di GitHub partono solo a mano;
- il [README](#readme) descrive ciò che la modifica aggiunge o cambia;
- documentazione, registro e inventario delle licenze sono aggiornati;
- il responsabile del progetto ha approvato la modifica.

## README

Ogni pull request aggiorna il [README](README.md), con un'immagine o una descrizione.

1. **Dove.** Si modifica solo la sezione della propria area, tra `<!-- area: nome -->` e `<!-- fine area: nome -->`. Se la modifica ne riguarda più di una, si aggiornano tutte. Così i lavori in parallelo non entrano in conflitto.
2. **Che cosa.** Che cosa si può fare in più, i limiti tolti o aggiunti e i collegamenti ai nuovi documenti. Per un lavoro interno, senza effetti visibili, basta una frase su ciò che migliora.
3. **Solo ciò che esiste ed è provato.** Si distingue tra QEMU e computer fisico. I dati personali non si inseriscono.
4. **Immagini.** Se cambia qualcosa di visibile si aggiunge o si sostituisce una schermata reale, prodotta da uno scenario, con testo alternativo e una didascalia che dice dove è stata ripresa. Prototipi, mockup e riferimenti si indicano come tali. Le immagini stanno accanto ai documenti dell'area, in JPEG quando possibile, sotto i 400 KB.
5. **Avanzamento.** Si aggiornano le voci interessate in [`docs/avanzamento.md`](docs/avanzamento.md), poi `cargo nova progress` riscrive la statistica. Le percentuali non si modificano a mano: `cargo nova check` fallisce se non corrispondono. In caso di conflitto si uniscono le voci e si ripete il comando.
6. **Parti comuni.** L'introduzione cambia solo quando non è più vera. Una nuova area ha una propria sezione con gli stessi delimitatori.

| Area | Contenuto |
|---|---|
| `kernel` | Avvio, kernel, programma iniziale e gestore dei servizi |
| `driver` | Dispositivi, driver e diagnostica |
| `file` | Filesystem, volumi e copie di sicurezza |
| `rete` | Protocolli e servizio di rete |
| `audio` | Servizio audio e suoni di sistema |
| `finestre` | Servizio grafico, schermi e input |
| `desktop` | Componenti, desktop e applicazioni native |
| `applicazioni` | Pacchetti, archivi e libreria standard |
| `linux` | Programmi per Linux |
| `installazione` | Installazione, aggiornamenti e riparazione |
| `sicurezza` | Utenti, permessi, segreti e registro |
| `browser` | NOVA Browser e RustyVault |
| `intelligenza` | Intelligenza artificiale locale |

## Comandi

Tutti i comandi sono descritti in [Build e test](docs/development/build-e-test.md).
