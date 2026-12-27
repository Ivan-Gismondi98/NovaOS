# Terminale

Un terminale sta tra i tasti dell'utente e i programmi da riga di comando: mostra ciò che si scrive, permette di correggere la riga, trasforma Ctrl+C in un segnale. Le scelte sono nella decisione [0161](../decisions/0161-terminale.md).

**Stato:** funzionano `bash`, `less` e `nano` di Ubuntu, in una prova che preme i tasti e legge i byte mostrati. Manca la finestra: chi la realizza deve interpretare colori e posizioni del testo.

## Parti

| Parte | Compito |
|---|---|
| `terminal/nova-terminal` | Regole del terminale, come su Linux: righe, eco, tasti speciali, conversioni. Senza chiamate al sistema, si prova ovunque |
| `terminal/nova-terminal-host` | Per la finestra: avvia un programma con un terminale, ne raccoglie ciò che mostra e gli porta i tasti |
| `terminal/nova-terminal-client` | Per i programmi: lettura, impostazioni, dimensione, gruppi |
| `compat/nova-linux-runtime` | Lo offre ai programmi per Linux come ingresso, uscita, errori e `/dev/tty` |

## Uso da una finestra

1. `Host::new` con la dimensione in righe e colonne.
2. `prepare` dà gli handle da consegnare al programma tra i [dati di avvio](../../userland/nova-program/src/startup.rs): tre `Signals`, nell'ordine dato, e il servizio `terminale`. Poi `started` con il processo.
3. A ogni avvenimento di `handles`: `serve`, poi `take_shown` per i byte da mostrare.
4. `type_bytes` per i tasti, `resize` se cambia la dimensione, `hang_up` alla chiusura. `is_busy` indica se si interromperebbe un programma.

I byte mostrati arrivano da programmi non affidabili: la finestra deve accettare qualunque sequenza.

## Segnali e gruppi

I tasti e Ctrl+C raggiungono solo il gruppo in primo piano, scelto dalla shell. Un programma in secondo piano che legge viene sospeso, come su Linux. Alla chiusura tutti ricevono `SIGHUP`.

Ogni programma avviato da un altro si presenta al terminale, che ne assegna il numero e può fermarlo: Ctrl+C chiude subito chi non ha una propria funzione per riceverlo.

## Limiti

- Un terminale serve i programmi avviati dal primo, fino a 48 insieme.
- Un programma in secondo piano può sempre scrivere: `TOSTOP` non ha effetto.
- `setsid` non stacca un programma dal terminale.
- Mancano velocità della linea e controllo del modem, che qui non hanno un significato.
- I programmi NOVA scritti con la libreria standard non lo usano ancora.

## Prove

- `cargo test --package nova-terminal`: 1500 sequenze casuali di tasti, scritture, letture e impostazioni, confrontate con quelle registrate da un terminale di Linux. `scripts/registra-terminale.py` ne registra altre.
- `cargo nova run --scenario linux-terminale`: correzione della riga nella shell e nel terminale, dimensione, Ctrl+C, Ctrl+Z, `fg`, `jobs`, Ctrl+D, `less`, `nano`, fine della shell e chiusura della finestra.
