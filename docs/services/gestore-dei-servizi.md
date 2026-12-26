# Gestore dei servizi

`nova-service-manager` avvia i servizi, li collega tra loro e li riavvia se si interrompono. È un programma senza privilegi: può avviare solo i programmi che ha ricevuto, con le pagine che gli sono state assegnate. Le scelte e i motivi sono nella [decisione 0011](../decisions/0011-avvio-e-servizi.md).

## Avvio di un programma

Chi vuole avviare un programma ne possiede l'handle, con il diritto `START`. Non serve accedere al suo contenuto e non si può modificare.

| Chiamata | Effetto |
|---|---|
| `Start` | Avvia il programma con un numero di pagine, di cui alcune per lo stack, due argomenti e, se serve, un handle |
| `Wait` | Attende anche la fine di un processo |
| `GetOutcome` | Restituisce l'esito: codice di uscita, errore del processore o arresto |
| `Stop` | Ferma il processo, se l'handle ha il diritto `STOP` |

Le pagine concesse si sottraggono a chi avvia, e tornano disponibili quando il processo e tutti quelli che ha avviato sono finiti. Un programma non può quindi superare il proprio limite avviandone altri.

## Protocollo

Provvisorio, definito in `services/nova-supervision`.

| Messaggio | Da | A | Contenuto |
|---|---|---|---|
| `DEFINE` | Chi avvia il gestore | Gestore | Nome, pagine, argomenti, regola di riavvio e programma |
| `ENDED` | Gestore | Chi lo ha avviato | Servizio finito e non più riavviato, con l'esito |
| `CONNECT` | Servizio | Gestore | Nome del servizio cercato |
| `CONNECTED`, `UNAVAILABLE` | Gestore | Servizio | Canale verso il servizio, oppure un rifiuto |
| `CLIENT` | Gestore | Servizio | Canale verso un nuovo client |

Dopo il collegamento i due programmi comunicano direttamente. Se il servizio si interrompe, il client riceve `Closed`, chiede un nuovo canale e ripete la richiesta.

## Riavvii

- Con la regola `OnFailure` un servizio viene riavviato dopo ogni fine diversa dall'uscita con codice zero.
- L'attesa parte da 10 ms e raddoppia a ogni interruzione.
- Alla quinta interruzione ravvicinata il gestore rinuncia e lo comunica.
- Dopo 10 secondi di attività il conteggio riparte.

Un servizio lento non blocca il gestore: nessun invio attende e a ogni giro si legge al massimo un messaggio per servizio.

## Prove

Su Linux: definizioni valide ed errate, attese crescenti, rinuncia e ripresa del conteggio.

In QEMU, scenario `servizi`:

- un programma ne avvia altri 40 circa, li ferma, ne legge gli esiti e prova a superare le proprie pagine;
- richieste di avvio errate o senza diritti vengono rifiutate;
- due client completano 80 richieste mentre il servizio si interrompe e riparte;
- un servizio sempre difettoso viene abbandonato;
- alla fine nessun oggetto, messaggio o pagina resta occupato.

Riesce anche con il kernel ottimizzato e con 1 e 8 processori. Senza il controllo sulle pagine cedute, la prova fallisce.

## Limiti attuali

- Al massimo 7 servizi per gestore, perché un'attesa accetta 16 oggetti.
- Il gestore non si accorge di un servizio attivo che non risponde: mancano i controlli periodici.
- Mancano dipendenze dichiarate, avvio su richiesta e registri strutturati, previsti con i servizi di base della Fase 9.
- Qualsiasi servizio può chiedere di collegarsi a qualsiasi altro: le regole di accesso arriveranno con identità e permessi, nella Fase 9.
- Funziona solo nelle prove: il [programma iniziale](avvio-del-sistema.md) non lo usa ancora.
