# Applicazioni candidate per RustyStore

- **Stato:** proposta, nessuna applicazione è approvata, portata o provata su NOVA OS.
- **Verifica dei dati:** 26 dicembre 2026.
- **Fonte di partenza:** [awesome-alternatives-in-rust](https://github.com/TaKO8Ki/awesome-alternatives-in-rust), 78 voci, indicata dal responsabile del progetto.
- **Riferimenti:** specifica REV17, cap. 14, 15 e 19; REV10, cap. 5-6; REV11, cap. 3; DO, cap. 6.

[RustyStore](rustystore.md) esiste, senza un archivio di NOVA OS. Questo documento seleziona i programmi di terze parti che potrebbe offrire e indica che cosa serve prima. Ogni programma conserva nome, autori e licenza originali e non si presenta come applicazione NOVA (REV15, cap. 7).

## In sintesi

- Delle 78 voci, 46 sono candidate, sette delle quali si sovrappongono ad applicazioni Rusty. Le altre 32 non sono adatte.
- Conviene partire da quattro programmi: **hexyl, ripgrep, fd e dust**.
- L'elenco contiene quasi solo strumenti da terminale. Le applicazioni con finestra propria sono tre: Furtherance, Alacritty e WezTerm. Per un negozio rivolto a tutti serviranno anche altre fonti.
- L'offerta tramite RustyStore richiede la Fase 14. Le prove tecniche possono iniziare prima.

## Che cosa serve prima

Essere scritto in Rust non basta: questi programmi usano la libreria standard di Rust e, quasi tutti, il crate `libc`. Esistono due strade:

1. **Versione nativa:** richiede il supporto di NOVA OS nella libreria standard di Rust e nei crate di sistema, poi il porting del singolo programma.
2. **Versione Linux:** passa dal livello di compatibilità (cap. 15). Nello Store resta distinta dalle applicazioni native.

La REV16 assegna la prima alla Fase 8, con la rete nella Fase 10, e la seconda alla Fase 14B. La versione nativa è la via preferita.

Le fasi nelle tabelle indicano **la prima prova tecnica realistica**, per una versione nativa. Sono stime, da rivedere se il programma richiede codice C (REV16, S-02):

| Fase | Che cosa rende possibile |
|---|---|
| 8 | Programmi che leggono file e scrivono testo |
| 9 | Programmi che leggono dati su processi e sistema, con permessi espliciti |
| 10 | Programmi che usano la rete |
| 13 | Programmi interattivi a tutto schermo nel terminale e applicazioni grafiche |
| 14 | Pacchetti, firma, permessi dichiarati e distribuzione nello Store |

## Da dove partire

| Ordine | Programma | Funzione | Alternativa a | Licenza | Ultima versione | Componenti | Fase |
|---|---|---|---|---|---|---|---|
| 1 | [hexyl](https://github.com/sharkdp/hexyl) | Mostra il contenuto binario di un file | hexdump | MIT o Apache-2.0 | 0.17.0, feb 2026 | 33, nessuno in C | 8 |
| 2 | [ripgrep](https://github.com/BurntSushi/ripgrep) | Cerca testo nei file | grep | MIT o Unlicense | 16.0.0, nov 2026 | 39, nessuno in C | 8 |
| 3 | [fd](https://github.com/sharkdp/fd) | Cerca file e cartelle | find | MIT o Apache-2.0 | 10.5.2, nov 2026 | 58; jemalloc, in C, si può escludere | 8 |
| 4 | [dust](https://github.com/bootandy/dust) | Mostra che cosa occupa spazio | du | Apache-2.0 | 1.2.8, nov 2026 | 61, nessuno in C | 8 |

Hanno licenze permissive, versioni recenti, poche dipendenze e nessun bisogno di rete o grafica. Insieme mettono alla prova lettura dei file, visita delle cartelle, più thread e uscita su terminale: sono quindi anche un buon collaudo del sistema. hexyl è il più semplice e adatto al primo tentativo.

Come seconda tappa si propongono **bat**, **coreutils** e **Helix**, che chiedono di più al sistema.

## Altre candidate

"T" indica un programma da terminale, "TI" uno interattivo a tutto schermo, "G" uno grafico.

### File e testo

| Programma | Funzione | Alternativa a | Licenza | Ultima versione | Tipo | Dipendenze e osservazioni | Fase |
|---|---|---|---|---|---|---|---|
| [bat](https://github.com/sharkdp/bat) | Mostra file con colori della sintassi | cat | MIT o Apache-2.0 | 0.27.0, nov 2026 | T | Oniguruma, in C; `ansi_colours` è LGPL-3.0 | 8 |
| [coreutils](https://github.com/uutils/coreutils) | Comandi di base | GNU coreutils | MIT | 0.13.0, nov 2026 | T | Si compila per gruppi di comandi; il codice prevede già Redox OS | 8 |
| [eza](https://github.com/eza-community/eza) | Elenca file | ls | EUPL-1.2 | 0.23.5, lug 2026 | T | libgit2, in C, si può escludere; usa utenti e gruppi | 9 |
| [lsd](https://github.com/lsd-rs/lsd) | Elenca file con icone | ls | Apache-2.0 | 1.2.0, dic 2025 | T | Come eza; ne basta uno | 9 |
| [zoxide](https://github.com/ajeetdsouza/zoxide) | Salta alle cartelle più usate | autojump, z | MIT | 0.11.0, dic 2026 | T | Nessuna in C; va integrato nella shell | 8 |
| [sd](https://github.com/chmln/sd) | Trova e sostituisce | sed | MIT | 1.0.0, nov 2023 | T | Nessuna in C; nessuna versione da tre anni | 8 |
| [xcp](https://github.com/tarka/xcp) | Copia file con avanzamento | cp | GPL-3.0 | 0.24.9, ott 2026 | T | Usa chiamate specifiche per la copia veloce | 8 |
| [rnr](https://github.com/ismaelgv/rnr) | Rinomina in serie | rename | MIT | 0.5.1, dic 2025 | T | Nessuna in C | 8 |
| [choose](https://github.com/theryangeary/choose) | Estrae colonne | cut | GPL-3.0 o successiva | 1.3.7, ago 2025 | T | Nessuna in C | 8 |
| [hck](https://github.com/sstadick/hck) | Estrae colonne | cut | MIT o Unlicense | 0.11.6, giu 2026 | T | Librerie di compressione in C | 8 |
| [jql](https://github.com/yamafaktory/jql) | Interroga file JSON | jq | MIT o Apache-2.0 | 9.0.6, dic 2026 | T | mimalloc, in C | 8 |
| [difftastic](https://github.com/Wilfred/difftastic) | Confronta codice secondo la struttura | diff | MIT | 0.72.0, ott 2026 | T | Analizzatori sintattici in C; uno è CeCILL-C | 8 |
| [stringsext](https://github.com/getreu/stringsext) | Estrae testo da file binari | strings | MIT o Apache-2.0 | 2.3.5, ott 2024 | T | Nessuna in C; aggiornamenti rari | 8 |
| [skim](https://github.com/skim-rs/skim) | Ricerca approssimata in un elenco | fzf | MIT | 5.9.0, ott 2026 | TI | mimalloc, in C; pseudo-terminale | 13 |
| [Helix](https://github.com/helix-editor/helix) | Editor di testo | Vim | MPL-2.0 | 25.07.1, lug 2025 | TI | Analizzatori sintattici in C; plugin linguistici esterni | 13 |

### Shell, rete e uso quotidiano

| Programma | Funzione | Alternativa a | Licenza | Ultima versione | Tipo | Dipendenze e osservazioni | Fase |
|---|---|---|---|---|---|---|---|
| [Nushell](https://github.com/nushell/nushell) | Shell con dati strutturati | bash, PowerShell | MIT | 0.118.0, dic 2026 | T | 573 componenti; SQLite e libgit2, in C | 13 |
| [Starship](https://github.com/starship/starship) | Prompt configurabile | Spaceship | ISC | 1.28.1, dic 2026 | T | Richiede una shell compatibile | 13 |
| [Zellij](https://github.com/zellij-org/zellij) | Più pannelli nel terminale | tmux | MIT | 0.46.2, dic 2026 | TI | 395 componenti; OpenSSL, curl e SQLite, in C | 13 |
| [navi](https://github.com/denisidoro/navi) | Promemoria di comandi | tldr | Apache-2.0 | 2.24.0, feb 2026 | TI | Solo correzioni: l'autore indica un successore | 13 |
| [tealdeer](https://github.com/tealdeer-rs/tealdeer) | Esempi d'uso dei comandi | tldr | MIT o Apache-2.0 | 1.9.1, ott 2026 | T | Scarica le pagine; crittografia in C e Assembly | 10 |
| [xh](https://github.com/ducaale/xh) | Invia richieste HTTP | HTTPie | MIT | 0.26.3, ott 2026 | T | Crittografia e Oniguruma, in C | 10 |
| [cpc](https://github.com/probablykasper/cpc) | Calcolatrice con unità di misura | bc | Da chiarire | 5.0.0, ago 2026 | T | Vedere la sezione sulle licenze | 10 |
| [Furtherance](https://github.com/unobserved-io/Furtherance) | Registra il tempo dedicato alle attività | Toggl Track | GPL-3.0 o successiva | 26.7.0 nel sorgente | G | Interfaccia `iced`, GPU, SQLite; sincronizzazione facoltativa | 13 |

### Sviluppo

Alcuni possono essere integrati nel futuro NOVA IDE, che ammette componenti maturi esterni (REV10, cap. 3).

| Programma | Funzione | Alternativa a | Licenza | Ultima versione | Tipo | Dipendenze e osservazioni | Fase |
|---|---|---|---|---|---|---|---|
| [tokei](https://github.com/XAMPPRocky/tokei) | Conta le righe di codice | cloc | MIT o Apache-2.0 | 15.0.0, set 2026 | T | Nessuna in C | 8 |
| [just](https://github.com/casey/just) | Esegue comandi di progetto | make | CC0-1.0 | 1.60.0, dic 2026 | T | Avvia altri programmi; richiede una shell | 8 |
| [hyperfine](https://github.com/sharkdp/hyperfine) | Misura i tempi dei comandi | time | MIT o Apache-2.0 | 2.0.0, ott 2026 | T | Contatori di prestazioni di Linux | 9 |
| [delta](https://github.com/dandavison/delta) | Mostra le differenze di Git | diff | MIT | 0.25.0, dic 2026 | T | libgit2, SQLite e Oniguruma, in C; `ansi_colours` è LGPL-3.0 | 8 |
| [GitUI](https://github.com/gitui-org/gitui) | Interfaccia per Git | lazygit | MIT | 0.28.1, mar 2026 | TI | libgit2, libssh2 e OpenSSL, in C | 13 |
| [Ruff](https://github.com/astral-sh/ruff) | Controlla e formatta Python | Flake8 | MIT | 0.17.8, dic 2026 | T | jemalloc, in C | 8 |
| [dprint](https://github.com/dprint/dprint) | Formatta codice | Prettier | MIT | 0.67.2, dic 2026 | T | Scarica plugin e li esegue in WebAssembly | 10 |
| [Shellharden](https://github.com/anordal/shellharden) | Corregge script di shell | ShellCheck | MPL-2.0 | 4.3.2, giu 2026 | T | Nessuna dipendenza | 8 |
| [RustPython](https://github.com/RustPython/RustPython) | Interprete Python | CPython | MIT | 0.6.0, ott 2026 | T | Componenti LGPL-3.0 e librerie in C | 10 |
| [Deno](https://github.com/denoland/deno) | Esegue JavaScript e TypeScript | Node.js | MIT | 2.9.10, dic 2026 | T | Motore V8, in C++: porting molto impegnativo | 10 |
| [mise](https://github.com/jdx/mise) | Gestisce versioni degli strumenti | nvm | MIT | 2026.12.18, dic 2026 | T | Scarica e installa programmi fuori dallo Store | 10 |
| [fnm](https://github.com/Schniz/fnm) | Gestisce versioni di Node.js | nvm | GPL-3.0 | 1.39.0, mar 2026 | T | Utile solo se Node.js funziona su NOVA OS | 10 |

mise e fnm installano altri eseguibili. Prima di ammetterli serve una regola dello Store su questo comportamento.

## Sovrapposizioni con le applicazioni Rusty

La specifica non vieta programmi di terze parti con le stesse funzioni. Si propone di non metterli in evidenza finché l'applicazione NOVA corrispondente non è matura.

| Programma | Si sovrappone a | Licenza | Ultima versione | Tipo | Dipendenze e osservazioni | Fase |
|---|---|---|---|---|---|---|
| [broot](https://github.com/Canop/broot) | RustyFiles | MIT | 1.63.0, dic 2026 | TI | Notifiche sui file di Linux | 13 |
| [dua](https://github.com/Byron/dua-cli) | RustyFiles, in parte | MIT | 3.2.0, dic 2026 | TI | Elimina file; un componente è CDDL-1.0 | 13 |
| [bottom](https://github.com/ClementTsang/bottom) | RustyMonitor | MIT | 0.16.1, dic 2026 | TI | Legge dati di sistema propri di ogni piattaforma | 13 |
| [Zenith](https://github.com/bvaisvil/zenith) | RustyMonitor | MIT | 0.15.2 nel sorgente | TI | Come bottom, che ha pubblicazioni verificabili | 13 |
| [procs](https://github.com/dalance/procs) | RustyMonitor | MIT | 0.14.12, giu 2026 | T | Legge `/proc` di Linux | 9 |
| [Alacritty](https://github.com/alacritty/alacritty) | RustyTerminal | Apache-2.0; nel repository anche MIT | 0.17.0, apr 2026 | G | OpenGL ES 2.0; FreeType e Fontconfig, in C | 13 |
| [WezTerm](https://github.com/wezterm/wezterm) | RustyTerminal | MIT | 20240203, feb 2024 | G | Molte librerie in C; dopo il 2024 solo versioni di sviluppo | 13 |

Per bottom, Zenith e procs va definito quali dati sui processi altrui può vedere un'applicazione in sandbox.

## Licenze: punti da risolvere

Per ogni candidata sono stati confrontati il file di licenza del repository e i metadati. Per i programmi pubblicati su crates.io, tranne Deno, sono state lette anche le licenze dichiarate dai componenti usati su Linux x86-64. Non è un parere legale.

| Programma | Osservazione | Proposta |
|---|---|---|
| cpc | Il pacchetto 5.0.0 su crates.io è MIT; il sorgente attuale, con lo stesso numero di versione, è AGPL-3.0 | Chiedere chiarimenti all'autore prima di offrirlo |
| bat, delta | Includono `ansi_colours`, LGPL-3.0 o successiva | Verificare gli obblighi del collegamento statico, normale in Rust |
| RustPython | Include quattro componenti `malachite`, LGPL-3.0 | Stessa verifica |
| dua | Include `inferno`, CDDL-1.0 | Verificare gli obblighi sul sorgente |
| difftastic | Include `tree-sitter-newick`, CeCILL-C, visibile solo nel file di licenza | Leggere i file, non solo i metadati |
| fnm, Furtherance, xcp, choose | GPL-3.0 | Distribuire anche il sorgente corrispondente |
| eza, Helix, Shellharden | EUPL-1.2 o MPL-2.0 | Rendere disponibile il sorgente, comprese le modifiche |

Molti altri programmi contengono piccoli componenti MPL-2.0, per esempio `option-ext`. RustyStore dovrà quindi conservare per ogni pacchetto l'elenco dei componenti e i relativi avvisi, come chiede la REV11.

Attenzione anche ai nomi su crates.io: `dog` e `zenith` sono progetti diversi da quelli dell'elenco, e `helix-term` è un segnaposto. I pacchetti vanno preparati dalla fonte ufficiale.

## Richieste dal responsabile del progetto

Le diciotto [applicazioni di ArtCraft](artcraft.md), non presenti nell'elenco di partenza, sono state chieste il 29 dicembre 2026. Si distribuiscono come programmi per Linux, nella versione ufficiale. WordCraft funziona in QEMU; le altre sono da provare.

## Voci non proposte

| Motivo | Voci |
|---|---|
| Server, infrastruttura o sviluppo specialistico | youki, pgrust, Quickwit, drill, Lemmy, SWC, deno_lint |
| Librerie, non applicazioni | mrml, tch-rs, rocketmq-rust, Tantivy |
| Legate a Linux, ad Arch Linux o al firmware | systeroid, paru, oreboot |
| In contrasto con il modello di permessi di NOVA OS | please, alternativa a sudo |
| Non più mantenute o non operative, per dichiarazione degli autori | ytop, libreddit |
| Ultima pubblicazione su crates.io nel 2023 o prima | Pleco, frawk, eva, nat, frum, rip, huniq, rargs, fastmod, RSLint |
| Stato non verificato, o preferibile un'alternativa | ion, sad, dog, Amp, intelli-shell |

Pleco è inoltre GPL-3.0 nel repository e MIT su crates.io. Il successore di libreddit, Redlib, non è nell'elenco e non è stato valutato.

## Criteri proposti per l'ammissione

1. Licenza verificata nel sorgente della versione distribuita, componenti compresi.
2. Pacchetto costruito dalla fonte ufficiale, con versione e impronta registrate.
3. Nome, autori, licenza e sito originali ben visibili, con la distinzione tra nativo e Linux.
4. Permessi dichiarati e prova in ambiente isolato.
5. Un responsabile per gli aggiornamenti e le segnalazioni di sicurezza.

## Metodo e limiti

- Dati ricavati dai file dei repository, da crates.io e dai pacchetti pubblicati. Nessun programma è stato compilato o eseguito.
- "Componenti" conta il programma e i crate usati su Linux x86-64 con le opzioni predefinite, inclusi quelli per la compilazione.
- "Nessuna in C" significa che non sono stati trovati crate che compilano o collegano codice C, a parte la libreria C di sistema. Su NOVA OS il risultato potrà cambiare.
- Per Helix, WezTerm, Zenith, Furtherance e Deno le dipendenze sono state lette solo dai file del progetto, senza l'esame completo delle licenze dei componenti.
- La manutenzione è valutata dalla data dell'ultima versione, non dall'attività quotidiana. Le vulnerabilità note non sono state esaminate.
- I dati invecchiano: vanno ricontrollati prima di preparare qualsiasi pacchetto.
