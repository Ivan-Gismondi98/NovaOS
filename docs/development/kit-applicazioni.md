# Kit per scrivere applicazioni

Con il kit si scrive, si prova e si impacchetta un'applicazione di NOVA OS **senza il repository del sistema e senza rete**. È una cartella sola, che si può spostare.

**Stato: sperimentale, per uso interno.** La licenza di NOVA OS non è ancora scelta, quindi il kit non va distribuito. Le interfacce possono cambiare, vedere [Versioni](#versioni).

## Creare il kit

Dalla radice del repository, su Linux o in WSL:

```sh
cargo nova sdk ~/nova-kit
```

La cartella non deve esistere. Serve la rete solo se mancano le librerie di terze parti già scaricate da una compilazione di NOVA OS.

| Nel kit | Contenuto |
|---|---|
| `nova-sdk` | Il programma con cui si lavora |
| `libreria-standard` | La libreria standard di Rust per NOVA OS, già compilata per x86-64 e ARM64 |
| `sistema` | Descrizione di NOVA OS per il compilatore |
| `librerie` | Sorgenti di `nova-app` e delle librerie del sistema che usa |
| `terze-parti`, `Cargo.lock` | Librerie di terze parti, con le proprie licenze, nelle versioni provate |
| `rust.txt` | Versione di Rust richiesta |
| `LEGGIMI.md` | Questa pagina |

## Primo progetto

Serve Rust, nella versione di `rust.txt`: `rustup toolchain install <versione>`.

```sh
~/nova-kit/nova-sdk new editor        # crea la cartella `editor`
cd editor
~/nova-kit/nova-sdk test              # esegue le prove su questo computer
~/nova-kit/nova-sdk build             # compila per NOVA OS
```

Il nome della cartella è l'identificativo dell'applicazione: lettere minuscole, cifre e trattini, fino a 32 caratteri.

| Modello | Contenuto |
|---|---|
| `finestra` | Una finestra con un pulsante, che ricorda il proprio stato |
| `file` | Apre un file scelto dall'utente, ne conta le parole e salva il risultato |
| `suono` | Registra dal microfono, conserva e riproduce |
| `schermo` | Legge lo schermo e ne copia il colore negli appunti |
| `servizio` | Senza finestra: conta le parole per le applicazioni che lo richiedono |
| `cliente` | Una finestra che usa quel servizio, se si chiama `conta-parole` |
| `domanda` | Fa una domanda al modello linguistico del computer e ne mostra la risposta |

Si sceglie con `--template file`; senza indicarlo vale `finestra`.

```text
editor/
├── Cargo.toml          un normale progetto Rust
├── applicazione.txt    nome, versione, editore e permessi
├── file/               facoltativa: ciò che l'applicazione trova in /applicazione
└── src/main.rs
```

`build` prepara in `target/applicazione` ciò che andrà nel pacchetto. La prima volta compila anche le librerie, in circa un minuto.

## Pubblicare

```sh
nova-sdk key ~/chiavi/editor                       # una volta sola
nova-sdk package --key ~/chiavi/editor             # crea editor-0.1.0.nova
```

La chiave dimostra che gli aggiornamenti vengono da chi ha pubblicato l'applicazione. **Va conservata al sicuro e fuori dal progetto**: chi la perde non può più aggiornare l'applicazione. Chi la possiede può cederla con `nova-sdk change-key`.

Il pacchetto è per i computer con processore x86-64. Per quelli ARM64 se ne crea un altro, dallo stesso progetto e con la stessa chiave:

```sh
nova-sdk package --key ~/chiavi/editor --processor arm64   # crea editor-0.1.0-arm64.nova
```

Non serve un computer ARM64. I due pacchetti possono stare nello stesso archivio: ogni computer riceve il proprio.

Per un aggiornamento si aumenta `versione` in `applicazione.txt`.

## Che cosa può fare un'applicazione

Un'applicazione è un programma Rust normale. File, rete, thread e orologio si usano con la libreria standard; `nova-app` aggiunge il resto.

| Per | Si usa | Permesso |
|---|---|---|
| Finestra e componenti | `nova_app::run`, `nova_app::ui` | |
| Un file scelto dall'utente | `nova_app::files` | |
| Conservare dati | `std::fs` in `/dati` | |
| Password e chiavi | `nova_app::secrets` | |
| Suoni | `nova_app::sound` | |
| Microfono | `nova_app::sound` | `microfono` |
| Copiare un testo negli appunti | `Application::take_copied_text` | |
| Immagini dello schermo | `nova_app::screen` | `schermo` |
| Domande al modello linguistico | `nova_app::intelligence` | `intelligenza` |
| File del pacchetto | `std::fs` in `/applicazione` | |
| Tutti i documenti | `std::fs` in `/documenti` | `documenti`, `modifica-documenti` |
| Internet | `std::net` | `rete` |
| Notifiche | `Application::take_notification` | `notifiche` |
| Un [servizio](#servizi) di un altro pacchetto | `nova_app::service` | |

La documentazione di ogni interfaccia si prepara dentro un progetto con `nova-sdk doc`, anche senza rete.

- Tutto il resto del computer non esiste, per l'applicazione. Un permesso si dichiara in `applicazione.txt`, con il motivo, e decide l'utente: `permesso = rete: Scaricare le previsioni`.
- L'interfaccia descrive la schermata a partire dallo stato, e il sistema la aggiorna. Tema, lettore dello schermo, tastiera e tocco funzionano senza altro codice.
- I suoni si leggono da un file WAV o si producono mentre escono, con i campioni al secondo più comuni: la conversione la fa la libreria. Il volume lo decide l'utente.
- Il modello linguistico lo sceglie e lo accende l'utente, e funziona senza rete. Riceve solo la domanda dell'applicazione, senza dati dell'utente. L'applicazione deve funzionare anche quando è spento, e non deve eseguire ciò che risponde: può sbagliare..
- Gli errori scritti con `eprintln!` finiscono nel registro del sistema.

## Servizi

Un servizio è un pacchetto senza finestra, che lavora per altre applicazioni: per esempio un dizionario usato da più editor.

```sh
nova-sdk new conta-parole --template servizio
nova-sdk new parole --template cliente
```

- Nel servizio, `applicazione.txt` contiene `tipo = servizio` e il programma chiama `nova_app::service::serve`. Nell'applicazione c'è `richiede = conta-parole 0.1.0`, e il programma chiama `connect` e poi `ask`.
- Parte con la prima applicazione che lo richiede e finisce dopo l'ultima. Ce n'è uno solo per utente, e va installato prima.
- Domande e risposte sono byte, fino a 64 KiB. Il significato lo decide chi scrive il servizio, che è anche chi lo documenta.
- **Un servizio controlla ciò che gli chiedono.** Può usarlo ogni applicazione che lo richiede: se ha un permesso, come la rete, non deve prestarlo a chi non lo ha. Riceve l'identificativo di chi chiede, garantito dal sistema.
- Ha una propria `/dati`. I permessi si concedono nelle Impostazioni, perché senza finestra non può comparire la domanda.

## Librerie di terze parti

Si aggiungono con `cargo add`, come in ogni progetto Rust. Se una non è nel kit, i comandi vogliono `--online`, che la scarica da crates.io. Non funzionano le librerie che contengono C o che chiamano direttamente un altro sistema operativo. Quelle che usano `getrandom` funzionano dalla versione 0.3.

`cargo check` e gli editor funzionano senza `nova-sdk`, ma controllano il programma per il computer di chi sviluppa.

## Versioni

`nova-app` ha una versione propria, diversa da quella del sistema.

- Fino alla 1.0 una versione minore, come da 0.1 a 0.2, può cambiare le interfacce. Una correzione, come da 0.1.0 a 0.1.1, no.
- Un'interfaccia da togliere resta per almeno una versione minore, segnata come superata: il compilatore indica che cosa usare al suo posto.
- `nova_app::ui` contiene i componenti del sistema e cambia più spesso del resto.
- Un'applicazione contiene le librerie con cui è stata compilata. Un'applicazione già pubblicata dipende solo dal kernel e dai servizi del sistema, che **oggi non garantiscono la compatibilità tra versioni**: fino alla prima versione stabile di NOVA OS può servire ricompilarla.
- La libreria standard compilata funziona solo con la versione di Rust in `rust.txt`: un kit nuovo può richiederne un'altra.

### Novità di 0.4

- `nova_app::service`: servizi, da offrire e da usare.
- `nova_app::intelligence`: domande al modello linguistico del computer.
- `Error::Disabled`, per una funzione che l'utente tiene spenta.

### Novità di 0.3

- `nova_app::screen`: immagini dello schermo.
- `Application::take_copied_text`: un testo negli appunti, per esempio da un pulsante «Copia».

### Novità di 0.2

- `nova_app::sound`: suoni e microfono.
- `Error::Denied`, per un permesso mancante. `Error` potrà crescere senza una nuova versione minore: un `match` vuole il caso `_`.

## Limiti

- Il kit si prepara e si usa su Linux e WSL. Su Windows e macOS non è provato.
- Non c'è un simulatore: la finestra si vede solo su NOVA OS, per esempio in QEMU.
- Una finestra sola per applicazione.
- Negli appunti c'è solo testo. Si incolla con Ctrl+V in un campo di testo: un pulsante «Incolla» non si può ancora fare.
- Un'immagine dello schermo contiene anche la finestra di chi la chiede, se è già aperta.
- Un servizio risponde a una domanda alla volta. Se si interrompe, l'applicazione lo ritrova solo dopo essere stata riavviata.
- Dei suoni compressi, come MP3, si occupa una libreria di terze parti.
- Se il servizio audio si interrompe, l'applicazione torna a suonare solo dopo essere stata riavviata.
