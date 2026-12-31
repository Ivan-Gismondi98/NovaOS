# Pacchetti

Un pacchetto è un solo file, con estensione provvisoria `.nova`, che contiene un'applicazione, o dei [caratteri](#caratteri), o un [modello linguistico](#modelli-linguistici), o un [servizio](#servizi), ed è firmato da chi l'ha prodotta. Le scelte e i motivi sono nelle decisioni [0060](../decisions/0060-formato-dei-pacchetti.md) e [0061](../decisions/0061-installazione-dei-pacchetti.md).

| Parte | Compito |
|---|---|
| `applications/nova-app-manifest` | Lettura del manifesto e confronto delle versioni |
| `applications/nova-package` | Formato, firma e impronte |
| `applications/nova-packages` | Regole dell'installazione, provate su Linux con un disco simulato |
| `applications/nova-package-service` | Il servizio `pacchetti`, unico a poter modificare le applicazioni |
| `applications/nova-package-protocol`, `nova-package-client` | Messaggi e accesso al servizio |
| `cargo nova key`, `cargo nova package`, `cargo nova change-key` | Creazione di chiavi e pacchetti, cambio di chiave |
| `applications/nova-repository`, `nova-repository-client` | [Archivi e aggiornamenti](archivi.md) |

## Creare un pacchetto

Fuori da questo repository si usa il [kit per scrivere applicazioni](../development/kit-applicazioni.md), che crea gli stessi pacchetti.

```sh
cargo nova key ~/chiavi/editor
cargo nova package editor --key ~/chiavi/editor --output editor.nova
```

La chiave va conservata al sicuro e **mai nel repository**. Chi la possiede può pubblicare aggiornamenti; chi la perde non può più farlo, né [sostituirla](#cambiare-chiave). Il comando non sostituisce una chiave esistente.

Un'applicazione per più processori ha un pacchetto per ognuno, con lo stesso identificativo e la stessa chiave.

## Cambiare chiave

Chi possiede ancora la vecchia chiave può cedere l'applicazione a una nuova:

```sh
cargo nova key ~/chiavi/editor-2027
cargo nova change-key editor --key ~/chiavi/editor --new <nuova chiave pubblica>
```

Il comando aggiunge al manifesto una riga `chiave-precedente`, firmata dalla vecchia chiave. Vale solo per quell'applicazione, e deve restare in tutte le versioni successive: così chi ha una versione vecchia passa direttamente all'ultima, anche dopo più cambi.

**Su ogni computer la vecchia chiave smette di valere quando vi si installa la prima versione firmata con quella nuova.**

## Manifesto

`editor/applicazione.txt`, accanto a `programma` e agli altri file:

```text
identificativo = editor
nome = Editor di testo
versione = 1.2.0
editore = Esempio
descrizione = Scrive e corregge testi
sistema = 0.1.0
richiede = dizionari 2.0.0
permesso = documenti: Aprire i tuoi file
```

| Chiave | Significato |
|---|---|
| `identificativo` | Nome della cartella: lettere minuscole, cifre e trattini, fino a 32 caratteri |
| `nome`, `editore` | Testo per l'utente. L'editore lo dichiara l'applicazione: conta la firma |
| `versione` | `MAGGIORE.MINORE.CORREZIONE` |
| `descrizione` | Facoltativa |
| `sistema` | Versione minima di NOVA OS, facoltativa |
| `tipo` | `caratteri` per un [pacchetto di caratteri](#caratteri), `modello` per un [modello linguistico](#modelli-linguistici), `servizio` per un [servizio](#servizi). Assente per un'applicazione |
| `ambiente` | `linux` per un [programma per Linux](#applicazioni-per-linux). Assente per NOVA OS |
| `processore` | `x86-64` o `arm64`: quello per cui sono compilati i programmi. Assente vale `x86-64`. Un computer diverso rifiuta il pacchetto. Non vale per caratteri e modelli, che vanno bene per tutti ([decisione 0390](../decisions/0390-pacchetti-per-piu-processori.md)) |
| `richiede` | Altra applicazione necessaria, o un [servizio](#servizi), in una versione compatibile. Si può ripetere |
| `chiave-precedente` | Chiave pubblica che ha ceduto l'applicazione, e la sua firma. Fino a 8, dalla più vecchia. La scrive `cargo nova change-key` |
| `terminale` | `sì` se l'applicazione si usa da riga di comando: si apre in [RustyTerminal](rustyterminal.md). Vale solo con `ambiente = linux` |
| `finestre` | `sì` se l'applicazione apre [finestre proprie](../compat/programmi-linux.md#finestre). Vale solo con `ambiente = linux`, e mai insieme a `terminale` |
| `memoria` | MiB che un'applicazione con `finestre = sì` o `terminale = sì` può usare, da 128 a 4096. Vale solo con `ambiente = linux`. Senza, 128. Se non sono liberi l'applicazione non si apre. RustyStore e le Impostazioni li mostrano prima di installare |
| `motore` | `sì` se l'applicazione disegna pagine web con un [motore isolato](../browser/nova-browser.md#che-cosa-può-fare-il-programma), nella cartella `motore` del pacchetto. Non vale con `ambiente = linux` |
| `permesso` | Risorsa richiesta e motivo, vedere [Permessi](../services/permessi.md). Si può ripetere |

Le altre chiavi sono errori. Una versione è compatibile se non è precedente e ha lo stesso numero maggiore; prima della 1.0.0 deve coincidere anche quello minore.

## Applicazioni per Linux

Con `ambiente = linux` il file `programma` è un programma o uno script per Linux, vedere [Programmi per Linux](../compat/programmi-linux.md). La cartella facoltativa `radice` contiene ciò che il programma cerca a partire da `/`, di solito le librerie:

```text
editor/
├── applicazione.txt
├── programma
└── radice/
    ├── lib64/ld-linux-x86-64.so.2
    ├── lib/x86_64-linux-gnu/libc.so.6
    └── usr/bin/…
```

Su [ARM64](../compat/programmi-linux.md#processori-arm64) le librerie stanno in `lib` e `lib/aarch64-linux-gnu`.

Le cartelle di `radice` compaiono in sola lettura. Quelle che il sistema offre a ogni applicazione, come `dati`, sono riservate: un pacchetto che le contiene non si avvia. Chi pubblica il pacchetto risponde delle licenze di ciò che vi copia.

## Caratteri

Con `tipo = caratteri` il pacchetto offre a ogni applicazione i caratteri di altre scritture. Contiene `applicazione.txt` e soltanto questi file:

| File | Contenuto |
|---|---|
| `caratteri.ttf` | Un file OpenType, al massimo 32 MiB |
| `licenza.txt` | La sua licenza |

- Un pacchetto con un programma o con altri file viene rifiutato, così come un manifesto che chiede permessi o altre applicazioni.
- **Li pubblica solo il progetto NOVA OS**: la firma deve essere quella che il sistema porta con sé in `aggiornamenti/chiave.txt`. Ogni applicazione interpreta questi file, quindi non basta che l'utente accetti chi li ha firmati. Finché manca la chiave definitiva vale quella di sviluppo, e nessun pacchetto si distribuisce.
- Si installano e si rimuovono dalle Impostazioni come un'applicazione, con la password di un amministratore. Valgono per tutti gli utenti.

Quando si apre un'applicazione con finestre, il [gestore](gestore-delle-applicazioni.md) chiede i caratteri al servizio dei pacchetti, che ne ricontrolla firma e impronta mentre li copia. La sessione ne tiene **una sola copia**, che ogni applicazione riceve in sola lettura: i servizi si chiamano `caratteri-1`, `caratteri-2` e così via, fino a 8. Quelli installati dopo arrivano alle applicazioni aperte da quel momento; quelli rimossi restano a chi li stava già usando, finché non si chiude. I programmi per Linux non li ricevono.

Le finestre delle applicazioni, la scrivania e RustyTerminal li usano per le lettere che mancano nei caratteri del sistema, con i pesi e l'a capo di ogni lingua. Non li usano ancora i titoli delle finestre. La scrivania li riceve all'accesso: vedere la [decisione 0252](../decisions/0252-caratteri-cjk.md).

## Modelli linguistici

Con `tipo = modello` il pacchetto contiene un modello per l'[intelligenza artificiale locale](../ai/ai-locale.md). Come i caratteri, vale solo se lo firma il progetto NOVA OS, non chiede permessi e non si avvia. Contiene `applicazione.txt` e soltanto questi file:

| File | Contenuto |
|---|---|
| `modello.gguf` | I pesi, in formato GGUF |
| `vocabolario.json` | Come dividere il testo nelle parti che il modello conosce |
| `licenza.txt` | Licenza del modello |

## Servizi

Con `tipo = servizio` il pacchetto contiene un programma senza finestra, che lavora per le applicazioni che lo scrivono in `richiede`. Si avvia con la prima e finisce dopo l'ultima: non si può aprire da solo. Ha una cartella `/dati` e permessi propri, che si concedono nelle Impostazioni. Può pubblicarlo chiunque, come un'applicazione, ma solo per NOVA OS.

Come si scrive è nella [guida del kit](../development/kit-applicazioni.md#servizi); i motivi sono nella [decisione 0363](../decisions/0363-servizi-delle-applicazioni.md).

## Formato

| Byte | Contenuto |
|---|---|
| 8 | `NOVAPKG` e versione del formato, 1 |
| 4 + 4 | Lunghezza del manifesto e dell'elenco |
| 32 | Chiave pubblica Ed25519 |
| | Manifesto |
| | Elenco: per ogni file percorso, lunghezza e impronta SHA-256 |
| 64 | Firma di tutto ciò che precede |
| | Contenuto dei file |

- Tutto si controlla prima dell'uso: prima la firma, poi ogni file mentre si legge.
- Un pacchetto non contiene comandi da eseguire durante l'installazione, collegamenti o percorsi che escono dalla cartella.
- Al massimo 16.384 file e 16 GiB.

**La firma dimostra chi ha prodotto il pacchetto e che nessuno lo ha alterato. Non dimostra che l'applicazione sia affidabile.**

## Installazione

```text
sessione ── password ──> identita ── canale di amministrazione ──> sessione
sessione ── autorizzazione ──> identita ── biglietto ──> sessione
sessione ── biglietto ──> pacchetti ── "chi lo ha chiesto?" ──> identita
sessione <── canale di amministrazione ── pacchetti
```

1. Il programma dell'utente invia l'intestazione. Il servizio controlla firma, versioni e dipendenze, e dice se l'editore è nuovo, già noto o con una chiave cambiata, e quale versione verrebbe sostituita.
2. Il programma mostra all'utente nome, editore, chiave e permessi, e intanto invia il contenuto. Il servizio confronta ogni file con la sua impronta.
3. L'utente accetta quella chiave e l'applicazione prende il proprio posto.

- Il biglietto vale una volta sola e per un minuto. Il canale che se ne ottiene permette di cominciare operazioni per 5 minuti. Finché i dati arrivano la scadenza si sposta: ciò che è stato confermato insieme si installa anche con una rete lenta.
- **Possono arrivare cinque pacchetti insieme**, uno per canale. Ognuno ha una propria cartella provvisoria e prende il suo posto da solo. Chi chiude il canale abbandona solo il proprio. I motivi sono nella [decisione 0340](../decisions/0340-installazioni-insieme.md).
- Chi ha scelto di [non riscrivere la password](impostazioni.md#installare-senza-password) riceve un canale che installa ma non rimuove.
- Senza quel canale una sessione può soltanto leggere l'elenco delle applicazioni, anche se l'utente è un amministratore.
- **Un identificativo resta di chi l'ha usato per primo**, anche dopo la rimozione: i pacchetti con un'altra chiave vengono rifiutati, se quella precedente non l'ha autorizzata.
- Una versione precedente viene rifiutata, così come la rimozione di un'applicazione di cui un'altra ha bisogno.
- La rimozione non elimina i dati degli utenti.
- Un'interruzione in qualsiasi momento lascia l'applicazione di prima o quella nuova, per intero. Il servizio completa o annulla il lavoro al riavvio.

Nel [registro delle operazioni](../services/registro-delle-operazioni.md) compaiono `amministrazione`, `applicazione-installata`, `applicazione-rimossa`, `editore-diverso` ed `editore-cambiato`, con l'esito.

## Prove

Su Linux: ogni bit alterato e ogni file interrotto dell'intestazione vengono rifiutati, così come una chiave sostituita, percorsi pericolosi, manifesti errati e cartelle con collegamenti. L'installazione, l'aggiornamento e la rimozione si interrompono in ogni punto. Cinque pacchetti arrivano un byte per volta a ciascuno, mentre uno si annulla e uno è alterato.

In QEMU, scenario `pacchetti`: un amministratore installa due applicazioni collegate, ne avvia una, la aggiorna, accetta una nuova chiave e la rimuove. Vengono rifiutati un pacchetto alterato, uno con un'altra firma, uno con la chiave sostituita, un biglietto già usato, la rimozione senza password, il sesto pacchetto insieme agli altri e ogni modifica senza autorizzazione. Alla fine Linux controlla disco e registro. Lo scenario `caratteri` rifiuta caratteri alterati, incompleti, di altri o guasti sul disco, poi li installa, li aggiorna e li rimuove mentre le applicazioni li usano. Lo scenario `impostazioni-applicazioni` ripete l'installazione con la [pagina delle Impostazioni](impostazioni.md#installare-applicazioni).

## Limiti attuali

- La scrivania, la schermata di accesso e le finestre di sistema non ricevono ancora i caratteri installati.
- Un pacchetto di caratteri contiene un solo file.
- Dalle Impostazioni si installa solo da un file. Per cercare in un [archivio](archivi.md) manca il programma.
- I dati di un'applicazione rimossa restano sul disco, e non c'è ancora un modo per eliminarli.
- Nessuna compressione.
- **Una chiave persa non si può sostituire, e una rubata non si può revocare.** Chi la ruba può anche cederla a sé stesso. Serve un'autorità riconosciuta da ogni computer, ancora da scegliere.
- Solo x86-64: il manifesto non indica ancora l'architettura.
