# Terminale

Un terminale sta tra i tasti dell'utente e i programmi da riga di comando: mostra ciò che si scrive, permette di correggere la riga, trasforma Ctrl+C in un segnale. Le scelte sono nella decisione [0161](../decisions/0161-terminale.md).

**Stato:** funzionano `bash`, `less` e `nano` di Ubuntu, in una prova che preme i tasti e legge i byte mostrati. La finestra è [RustyTerminal](../apps/rustyterminal.md).

## Parti

| Parte | Compito |
|---|---|
| `terminal/nova-terminal` | Regole del terminale, come su Linux: righe, eco, tasti speciali, conversioni. Senza chiamate al sistema, si prova ovunque |
| `terminal/nova-terminal-host` | Per la finestra: avvia un programma con un terminale, ne raccoglie ciò che mostra e gli porta i tasti |
| `terminal/nova-terminal-screen` | Per la finestra: celle, colori, cursore e cronologia dai byte mostrati; byte da inviare per tasti, mouse e testo incollato. Non disegna |
| `terminal/nova-terminal-client` | Per i programmi: lettura, impostazioni, dimensione, gruppi |
| `compat/nova-linux-runtime` | Lo offre ai programmi per Linux come ingresso, uscita, errori e `/dev/tty` |

## Uso da una finestra

1. `Host::new` con la dimensione in righe e colonne.
2. `prepare` dà gli handle da consegnare al programma tra i [dati di avvio](../../userland/nova-program/src/startup.rs): tre `Signals`, nell'ordine dato, e il servizio `terminale`. Poi `started` con il processo.
3. A ogni avvenimento di `handles`: `serve`, poi `take_shown` per i byte da mostrare.
4. `type_bytes` per i tasti, `resize` se cambia la dimensione, `hang_up` alla chiusura. `is_busy` indica se si interromperebbe un programma.

I byte mostrati arrivano da programmi non affidabili. `Screen` accetta qualunque sequenza:

1. `Screen::write` con ciò che `take_shown` restituisce, poi `take_replies` da consegnare a `type_bytes`.
2. `take_changed` dà le righe da ridisegnare, `rows` il contenuto, `cursor` posizione e forma. Un carattere largo occupa due celle.
3. `keys::key`, `keys::mouse` e `keys::paste` danno i byte da inviare, secondo le modalità scelte dal programma. Il testo incollato perde i caratteri di controllo.

Un programma non può leggere il titolo né gli appunti: la risposta arriverebbe come se l'avesse scritta l'utente. Il titolo lo sceglie il programma, quindi non va presentato come un'informazione del sistema.

## Terminali creati da un programma

Un editor come VSCodium crea un terminale con `/dev/ptmx` e vi avvia una shell, di solito con `forkpty`. Lo segue un processo a parte, con le stesse regole di RustyTerminal. Il processo avviato entra nel terminale quando lo chiede con `TIOCSCTTY`, e da allora lo vede come `/dev/tty`. I motivi sono nella [decisione 0328](../decisions/0328-terminali-creati-dai-programmi-linux.md).

## Segnali e gruppi

I tasti e Ctrl+C raggiungono solo il gruppo in primo piano, scelto dalla shell. Un programma in secondo piano che legge viene sospeso, come su Linux. Alla chiusura tutti ricevono `SIGHUP`.

Ogni programma avviato da un altro si presenta al terminale, che ne assegna il numero e può fermarlo: Ctrl+C chiude subito chi non ha una propria funzione per riceverlo.

## Limiti

- Un terminale serve i programmi avviati dal primo, fino a 48 insieme.
- Un programma in secondo piano può sempre scrivere: `TOSTOP` non ha effetto.
- `setsid` da solo non stacca un programma dal terminale: serve che poi ne prenda un altro.
- Mancano velocità della linea e controllo del modem, che qui non hanno un significato.
- Allargando la finestra le righe andate a capo non si ricompongono.
- Mancano immagini, collegamenti e colore della sottolineatura.
- Tra i programmi NOVA lo usa solo la [shell](../apps/shell.md#limiti): quelli che avvia ricevono la tastiera come un flusso.

## Prove

- `cargo test --package nova-terminal`: 1500 sequenze casuali di tasti, scritture, letture e impostazioni, confrontate con quelle registrate da un terminale di Linux. `scripts/registra-terminale.py` ne registra altre.
- `cargo test --package nova-terminal-screen`: sequenze, stili, caratteri larghi, dimensione, tasti; flussi a caso, anche divisi in ogni punto. Durante lo sviluppo 60.000 flussi a caso sono stati confrontati con `alacritty_terminal` 0.26: le differenze rimaste sono casi in cui si segue `xterm`, o suoi difetti.
- `cargo nova run --scenario linux`: due terminali creati da un programma, con la stessa prova che riesce su Linux.
- `cargo nova run --scenario linux-terminale`: correzione della riga nella shell e nel terminale, dimensione, Ctrl+C, Ctrl+Z, `fg`, `jobs`, Ctrl+D, `less`, `nano`, fine della shell e chiusura della finestra.
