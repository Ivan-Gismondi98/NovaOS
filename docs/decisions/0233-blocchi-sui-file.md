# 0233 — Blocchi sui file tra programmi

- **Stato:** Presa durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato l'unione il 28 dicembre 2026. I dettagli sono da rivedere
- **Riferimenti:** roadmap, Fase 14B; decisioni [0067](0067-programmi-linux.md) e [0068](0068-file-e-processi-linux.md)

## Contesto

Quando due programmi modificano lo stesso file si coordinano con un blocco: chi arriva secondo aspetta. NOVA OS non aveva nulla di simile, e i programmi Linux ricevevano un errore. SQLite, i gestori di pacchetti e `libpulse` ne hanno bisogno: senza, si rifiutano di lavorare oppure rischiano di sovrascriversi a vicenda.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Nel servizio dei file, che già conosce ogni file aperto da ogni programma | È l'unico che li vede tutti. Il kernel non cambia |
| Natura | Un avviso tra programmi: letture e scritture non lo controllano | Come su Linux. Un programma non può impedire agli altri di leggere un file che possono già leggere |
| Quali | Parti di un file, condivise o esclusive, e il file intero | Corrispondono a `fcntl` e a `flock` |
| Proprietario | Il programma, oppure il singolo file aperto. I due tipi non si vedono tra loro | Come su Linux |
| Fine | Con la chiusura del file, e sempre con la fine del programma | Un programma interrotto non lascia nulla di bloccato |
| Attesa | Il servizio risponde subito; chi vuole attendere riprova ogni 20 millesimi di secondo | Il servizio serve una richiesta alla volta e non deve ricordare chi aspetta |
| Limite | 128 blocchi per programma e per cartella concessa | Un programma non può occupare la memoria del servizio |

## Alternative

- **Rispondere sempre «riuscito».** Semplice, ma due programmi potrebbero rovinare lo stesso archivio credendosi protetti.
- **Blocchi obbligatori, come su Windows.** Un'applicazione potrebbe impedire a RustyFiles o alle copie di sicurezza di leggere un documento.
- **Avvisare chi attende.** Più rapido, ma il servizio dovrebbe conservare le attese e riconoscere quelle circolari. Si può aggiungere senza cambiare le richieste.

## Conseguenze

- Con molti programmi in attesa l'ordine non è garantito, e un'attesa circolare non si riconosce: su Linux `fcntl` risponderebbe `EDEADLK`.
- `flock` su un file ricevuto da chi ha avviato il programma risponde `ENOLCK`: su Linux il blocco resterebbe anche all'altro, qui no, e fingere sarebbe pericoloso. Lo stesso vale per le cartelle.
- Chi chiede quale programma occupa un file riceve il numero `-1`.
- Un programma che raggiunge lo stesso file da due cartelle concesse appare come due programmi diversi.
- Le applicazioni di NOVA OS li usano con `File::lock` della libreria standard di Rust.

## Verifica

Test di `nova-file-server`, che confrontano ventimila richieste a caso con un modello byte per byte. Scenario `linux`: due programmi con blocchi parziali, interi e attese; la stessa prova riesce su Linux. Scenario `std`: `File::lock` tra file aperti e copie. Scenario `linux-strumenti`: tre processi aggiornano insieme lo stesso archivio SQLite, e `flock` attende un altro programma.
