# Gestore dei servizi

`nova-service-manager` avvia i servizi secondo le dipendenze dichiarate, li collega tra loro, controlla che rispondano e li riavvia se si interrompono. È un programma senza privilegi: può avviare solo i programmi che ha ricevuto, con le pagine che gli sono state assegnate. Le scelte e i motivi sono nelle decisioni [0011](../decisions/0011-avvio-e-servizi.md) e [0026](../decisions/0026-servizi-con-dipendenze.md).

| Parte | Compito |
|---|---|
| `services/nova-supervision` | Protocollo, definizione di un servizio e regole di riavvio |
| `services/nova-service-registry` | Stati dei servizi e prossima azione da svolgere; si prova su Linux |
| `services/nova-service-manager` | Il programma: avvii, messaggi e controlli |
| `services/nova-service-declaration` | Lettura delle dichiarazioni sul disco e scelta dei servizi che possono partire; si prova su Linux |
| `services/nova-service` | Base comune dei servizi: risorse, controlli, client e collegamento ad altri servizi |

## Avvio di un programma

Chi vuole avviare un programma ne possiede l'handle, con il diritto `START`. Non serve accedere al suo contenuto e non si può modificare.

| Chiamata | Effetto |
|---|---|
| `Start` | Avvia il programma con un numero di pagine, di cui alcune per lo stack, due argomenti, altri [limiti](../kernel/processi.md#limiti) e, se serve, un handle |
| `Wait` | Attende anche la fine di un processo |
| `GetOutcome` | Restituisce l'esito: codice di uscita, errore del processore o arresto |
| `Stop` | Ferma il processo, se l'handle ha il diritto `STOP` |

Le pagine concesse si sottraggono a chi avvia, e tornano disponibili quando il processo e tutti quelli che ha avviato sono finiti. Un programma non può quindi superare il proprio limite avviandone altri.

## Definizione di un servizio

| Dato | Significato |
|---|---|
| Nome | Lettere minuscole, cifre e trattini |
| Avvio | Appena possibile, oppure su richiesta |
| Riavvio | Mai, oppure dopo un errore |
| Pagine e stack | Memoria che il servizio può occupare |
| Tempo di risposta | Limite per annunciarsi pronto e per rispondere ai controlli. Zero per i programmi che non inviano messaggi al gestore |
| Risorse | Se servono, il gestore le chiede a chi ha definito il servizio, a ogni avvio |
| Dipendenze | Servizi che devono essere pronti prima, fino a 8 |

Le dipendenze vanno definite prima, quindi un ciclo è impossibile. **Un servizio può collegarsi solo alle dipendenze che ha dichiarato.** Una dipendenza facoltativa, come `audio?`, viene attesa se c'è; se manca o è stata abbandonata il servizio parte comunque.

## Dichiarazione sul disco

Ogni servizio ha una cartella sul volume di sistema, `servizi/<nome>`, con il file `programma` e la dichiarazione `servizio.txt`:

```text
# Registro locale delle operazioni
pagine = 200
risposta = 10000
cartella = scrittura registro
```

| Chiave | Valori | Se manca |
|---|---|---|
| `pagine` | Numero di pagine da 4 KiB | È obbligatoria |
| `pagine-facoltative` | Pagine in più, per ciò di cui il servizio può fare a meno. Si aggiungono solo se sono al massimo un ottavo di quelle di tutto il sistema | Nessuna |
| `stack` | Pagine dello stack | Dimensione predefinita |
| `thread` | Thread nello stesso momento, compresi i programmi che avvia | 8 |
| `processore` | Percentuale di un processore: 200 ne indica due | Nessun limite |
| `priorita` | `ordinaria`, `secondo-piano`, `riposo` o `tempo-reale` | `ordinaria` |
| `avvio` | `sistema` o `richiesta` | `sistema` |
| `riavvio` | `errore` o `mai` | `errore` |
| `risposta` | Millisecondi, almeno 100 | Il servizio non comunica con il gestore |
| `dipendenze` | Nomi separati da uno spazio. Con `?` dopo il nome la dipendenza è facoltativa | Nessuna |
| `cartella` | `lettura` o `scrittura`, poi il percorso nel volume. Si può ripetere fino a 4 volte, una in meno per ogni dispositivo | Nessuna |
| `dispositivo` | `rete`, `wifi`, `audio`, `schermo` o `input`, anche più di uno separati da uno spazio: i canali verso i driver, nello stesso ordine e prima delle cartelle. Senza una scheda utilizzabile il servizio non parte. `input` indica tastiere, mouse e schermi tattili, che sono una sola risorsa e possono anche mancare. `versioni` indica i canali verso lo stato delle [versioni del sistema](../boot/versioni-del-sistema.md) e il posto libero. `orologio` permette di correggere la [data](orologio.md) | Nessuno |

Una chiave sconosciuta è un errore. Un servizio non riceve altro che i dispositivi e le cartelle dichiarati. Chi può scrivere in `servizi` decide quindi che cosa può fare ogni servizio: oggi nessun programma, dopo l'avvio, ha questo diritto.

Il [programma iniziale](avvio-del-sistema.md) legge le dichiarazioni, le ordina ed esclude quelle errate, senza dipendenze o con troppe pagine. Gli altri servizi partono comunque.

## Protocollo

Provvisorio, definito in `services/nova-supervision`.

| Messaggio | Da | A | Contenuto |
|---|---|---|---|
| `DEFINE`, `REFUSED` | Chi avvia il gestore, e risposta | | Definizione e programma; motivo del rifiuto |
| `NEED`, `GIVE` | Gestore, e risposta | | Risorse per un servizio che sta per partire |
| `ENDED` | Gestore | Chi lo ha avviato | Servizio finito e non più riavviato, con l'esito |
| `RESOURCES` | Gestore | Servizio | Le sue risorse, come primo messaggio e in risposta a `RENEW` |
| `RENEW` | Servizio, poi gestore | Gestore, poi chi lo ha avviato | Chiede di nuovo le risorse, senza fermarsi; la risposta è `GIVE` |
| `READY` | Servizio | Gestore | Può accettare client |
| `PING`, `PONG` | Gestore, e risposta | | Controllo periodico |
| `CONNECT` | Servizio, o chi avvia il gestore | Gestore | Nome del servizio cercato |
| `CONNECTED`, `UNAVAILABLE` | Gestore | Chi ha chiesto | Canale verso il servizio, oppure un rifiuto |
| `CLIENT` | Gestore | Servizio | Canale verso un nuovo client e nome del servizio che lo ha chiesto |
| `REST` | Servizio su richiesta | Gestore | Non ha più nulla da fare |

Dopo il collegamento i due programmi comunicano direttamente. Se il servizio si interrompe, il client riceve `Closed`, chiede un nuovo canale e ripete la richiesta.

## Avvio su richiesta

Chi cerca un servizio fermo riceve subito il canale: le richieste attendono nella coda finché il servizio non è pronto. Partono anche le sue dipendenze.

Per fermarsi il servizio invia `REST`. Il gestore chiude il canale e trattiene i nuovi client per l'avvio successivo; il servizio conclude con quelli che ha già ricevuto e termina. Così nessuna richiesta si perde nel passaggio.

## Interruzioni e riavvii

- L'attesa parte da 10 ms e raddoppia a ogni interruzione. Alla quinta ravvicinata il gestore rinuncia e lo comunica. Dopo 10 secondi di attività il conteggio riparte.
- Un servizio che non si annuncia, non risponde a un controllo o chiude il canale senza terminare viene fermato, e conta come interrotto.
- Se una dipendenza viene abbandonata, chi la attendeva non parte. Chi è già attivo continua: il suo canale si chiude e può decidere che cosa fare.
- Un servizio che ha finito il proprio lavoro soddisfa chi ne dipende.

Alla chiusura i servizi terminano nell'ordine inverso alle definizioni. Hanno 5 secondi in tutto, poi vengono fermati.

Un servizio lento non blocca il gestore: nessun invio attende e a ogni giro si legge al massimo un messaggio per servizio.

## Prove

Su Linux: definizioni valide ed errate, ordine di avvio, dipendenze finite, abbandonate o facoltative, avvio su richiesta, attese crescenti, risorse, controlli periodici e scadenze già passate.

In QEMU, scenario `servizi`:

- un programma ne avvia altri 40 circa, li ferma, ne legge gli esiti e prova a superare le proprie pagine;
- definizioni e richieste errate vengono rifiutate;
- due client completano 80 richieste mentre il servizio si interrompe e riparte; un terzo non raggiunge servizi che non ha dichiarato. Il servizio riceve i nomi corretti dei client;
- servizi che si interrompono sempre, non si annunciano, si bloccano o chiudono il canale vengono abbandonati, con chi ne dipende;
- un servizio su richiesta riparte ogni volta che serve;
- le risorse arrivano a ogni avvio e la chiusura segue l'ordine inverso;
- alla fine nessun oggetto, messaggio o pagina resta occupato.

Lo scenario è stato ripetuto 60 volte. Le ripetizioni hanno trovato due difetti rari, poi corretti: una scadenza ignorata se passava appena prima dell'attesa, e un client perso se arrivava mentre il servizio si fermava. Da qui il messaggio `REST`.

## Limiti attuali

- Al massimo 24 servizi per gestore e 8 client in attesa di servizi non pronti.
- I canali creati per i client contano tra i 256 oggetti del gestore finché restano aperti: un servizio che ne apre molti può impedire agli altri di collegarsi.
- Un servizio non ha limiti per l'uso del disco.
- Le dichiarazioni e i programmi non sono firmati.
- La sessione riceve soltanto i canali di [identità](identita.md), [permessi](permessi.md) e [segreti](segreti.md), quello verso la [rete](../network/servizio-di-rete.md) e quello del [servizio grafico](../display/finestre.md#collegamento) e un ingresso alle proprie [preferenze](preferenze.md); un'applicazione solo quelli dei propri segreti, dell'audio, delle finestre e, con il permesso, della rete.
