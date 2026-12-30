# Handle e messaggi

I programmi usano gli oggetti del kernel tramite handle e comunicano con messaggi. Le scelte e i motivi sono nella [decisione 0010](../decisions/0010-handle-e-messaggi.md).

## Handle e diritti

Un handle è un numero che vale solo nel processo che lo possiede. Il kernel lo collega a un oggetto e ai diritti su di esso. Un handle chiuso non torna valido, neanche se il suo posto viene riutilizzato.

| Oggetto | A che cosa serve |
|---|---|
| Evento | Un programma segnala, un altro attende |
| Capo di un canale | Invia e riceve messaggi con chi possiede l'altro capo |
| Capo di un flusso | Legge o scrive byte: vedere [Flussi di byte](#flussi-di-byte) |
| Capo di una coda | Invia o prende pacchetti: vedere [Code di pacchetti](#code-di-pacchetti) |
| Memoria condivisa | Pagine usate da più programmi: vedere [Memoria condivisa](memoria-condivisa.md) |
| Programma e processo | Avvio e controllo di altri programmi: vedere [Gestore dei servizi](../services/gestore-dei-servizi.md) |

Da un handle se ne possono derivare altri, con diritti uguali o minori. Chi possiede l'originale può **revocarli tutti insieme**, ovunque siano finiti: anche in altri processi o in un messaggio in viaggio. I capi dei canali non si duplicano, così la chiusura di uno arriva con certezza all'altro.

## Messaggi

Un messaggio contiene fino a 1024 byte e 4 handle, che passano al destinatario. Il kernel aggiunge il processo mittente: chi invia non può falsificarlo. Protocollo, versione e tipo sono campi separati, scelti dai due programmi.

- **Coda piena:** ogni capo contiene 8 messaggi. Chi invia attende, con una scadenza a scelta.
- **Spazio insufficiente:** il messaggio resta in coda e il destinatario sa quanto spazio serve.
- **Canale chiuso:** arrivano prima i messaggi già inviati, poi l'errore `Closed`. Vale anche quando un programma si interrompe.
- **Errore di invio:** gli handle tornano al mittente, con un numero nuovo.

`Wait` attende fino a 512 oggetti insieme. La funzione `wait` di `nova-rt` si ferma a 64, per stare anche in uno stack di poche pagine; `wait_with` arriva al massimo, con un elenco tenuto da chi chiama. La usa il servizio dei file.

## Code di pacchetti

`CreateQueue` crea una coda in un solo verso e ne restituisce i due capi. Servono ai programmi di altri sistemi, che hanno bisogno di messaggi più grandi e di capi da duplicare e inviare. Il motivo è nella [decisione 0323](../decisions/0323-programmi-che-collaborano.md); i servizi di NOVA OS usano i canali.

- Un pacchetto contiene fino a 128 KiB, una nota fino a 16 KiB e 128 handle. La coda ne tiene 512, e 256 KiB in tutto.
- `SendRecord` e `TakeRecord` non attendono: senza posto, o senza pacchetti, l'errore è `Busy`. Si attende con `Wait`.
- Chi prende sceglie se il resto di un pacchetto più lungo va perso, si legge dopo, o se guardare senza prendere.
- La memoria occupata conta a chi invia, almeno una pagina per pacchetto.
- Un capo che riceve viaggia solo se non può nascerne un cerchio: altrimenti `Busy`.

## Flussi di byte

Un flusso collega chi scrive a chi legge, per esempio l'uscita di un programma all'ingresso di un altro. Conserva fino a 16 KiB, nell'ordine e senza confini tra una scrittura e l'altra; non trasporta handle.

- I due capi si possono duplicare. Un capo si chiude quando ne scompaiono tutti gli handle.
- Lettura e scrittura non attendono: se manca il contenuto o il posto l'errore è `Busy`, e si attende con `Wait`. Le funzioni di `nova-rt` lo fanno da sole.
- Dopo la chiusura di chi scrive si leggono i byte rimasti, poi arriva l'errore `Closed`. Chi scrive lo riceve appena nessuno può più leggere.

## Limiti di risorse

| Risorsa | Limite |
|---|---|
| Handle aperti per processo | 256, o [1024](processi.md) per chi può avere più di 32 thread |
| Eventi, canali, flussi, programmi e processi creati da un processo e ancora esistenti | come sopra |
| Memoria di tutti i messaggi in coda | 16 MiB |
| Memoria di tutti i flussi e dei programmi creati da un file | 32 MiB, contata anche tra le pagine di chi li crea |

Un canale può viaggiare in un altro canale. Il kernel rifiuta l'invio se una coda finirebbe per contenere sé stessa: nessuno potrebbe più raggiungerla né liberarne la memoria.

## Dove si trova

| Parte | Compito |
|---|---|
| `kernel/nova-capability` | Diritti, revoca e tabella degli handle, senza `unsafe` |
| `kernel/nova-kernel`: `object.rs`, `channel.rs`, `pipe.rs`, `wait.rs` | Oggetti, canali, flussi e attese |
| `kernel/nova-kernel`: `process/calls.rs` | Controllo degli argomenti dei programmi |
| `kernel/nova-abi` | Numeri, errori e struttura dei messaggi |
| `userland/nova-rt`: `ipc.rs` | Funzioni per i programmi |

Regole per chi modifica il kernel:

- Ordine dei blocchi: `TRANSFERS`, poi i capi dei canali, poi lo scheduler.
- Una capability non si elimina mentre si tiene un blocco: può chiudere un canale e risvegliare altri thread.
- Chi attende si registra prima di controllare la condizione. Chi la cambia la modifica prima di risvegliare.

## Prove

Su Linux: riutilizzo degli handle, limite, diritti, revoca a più livelli, struttura dei messaggi.

In QEMU, scenario `messaggi`:

- handle chiusi, inventati, revocati o del tipo sbagliato;
- messaggi con indirizzi, lunghezze, versioni o numero di handle errati;
- coda piena, scadenze, ordine e contenuto;
- canali annidati e abbandonati, con la verifica che nessun oggetto resti in memoria;
- flussi pieni, chiusi, duplicati e con richieste errate;
- 1200 richieste tra sei coppie di programmi;
- servizi che non leggono, che si interrompono per errore o che vengono fermati.

Riesce anche con il kernel ottimizzato e con 1 e 8 processori. Senza il controllo dei cicli o senza la revoca, la prova fallisce.

## Limiti attuali

- Chiudere un handle non annulla l'attesa di un altro thread che lo sta usando.
- La memoria dei messaggi è comune: molti programmi ostili insieme possono occuparla. Gli altri ricevono un errore e il kernel continua.
