# Pacchetti

Un pacchetto è un solo file, con estensione provvisoria `.nova`, che contiene un'applicazione ed è firmato da chi l'ha prodotta. Le scelte e i motivi sono nella [decisione 0060](../decisions/0060-formato-dei-pacchetti.md).

| Parte | Compito |
|---|---|
| `applications/nova-app-manifest` | Lettura del manifesto e confronto delle versioni |
| `applications/nova-package` | Formato, firma e impronte |
| `cargo nova key`, `cargo nova package` | Creazione di chiavi e pacchetti |

L'installazione non esiste ancora: oggi un pacchetto si può creare e controllare.

## Creare un pacchetto

```sh
cargo nova key ~/chiavi/editor
cargo nova package editor --key ~/chiavi/editor --output editor.nova
```

La chiave va conservata al sicuro e **mai nel repository**. Chi la possiede può pubblicare aggiornamenti; chi la perde non può più farlo. Il comando non sostituisce una chiave esistente.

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
| `richiede` | Altra applicazione necessaria, in una versione compatibile. Si può ripetere |
| `permesso` | Risorsa richiesta e motivo, vedere [Permessi](../services/permessi.md). Si può ripetere |

Le altre chiavi sono errori. Una versione è compatibile se non è precedente e ha lo stesso numero maggiore; prima della 1.0.0 deve coincidere anche quello minore.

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
- Al massimo 4096 file e 16 GiB.

**La firma dimostra chi ha prodotto il pacchetto e che nessuno lo ha alterato. Non dimostra che l'applicazione sia affidabile.**

## Prove

Su Linux: ogni bit alterato e ogni file interrotto dell'intestazione vengono rifiutati, così come una chiave sostituita, percorsi pericolosi, manifesti errati e cartelle con collegamenti.

## Limiti attuali

- Nessuna compressione.
- Una chiave persa o rubata non si può sostituire né revocare.
- Solo x86-64: il manifesto non indica ancora l'architettura.
