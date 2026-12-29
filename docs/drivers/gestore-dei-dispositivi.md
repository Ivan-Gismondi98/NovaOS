# Gestore dei dispositivi e driver

`nova-device-manager` sceglie un driver per ogni dispositivo, lo avvia, controlla che risponda e lo riavvia se si interrompe. È un programma senza privilegi: usa solo i dispositivi e i programmi che ha ricevuto. Le scelte e i motivi sono nella [decisione 0013](../decisions/0013-gestore-dei-dispositivi.md).

Il modo in cui il kernel concede registri, interrupt e memoria è descritto in [Dispositivi](../kernel/dispositivi.md).

## Dichiarazione di un driver

Ogni driver ha una dichiarazione (`Manifest`, in `drivers/nova-driver-manifest`), consegnata insieme al programma.

| Campo | Uso |
|---|---|
| Nome e versione | Identificano il driver |
| Interfaccia e architetture | Un driver incompatibile viene rifiutato |
| Dispositivi | Modelli precisi o classi intere, fino a 4 |
| Accesso alla memoria | Senza, il driver riceve il dispositivo ma non può usare memoria condivisa né interrupt |
| Tempo reale | Il driver passa davanti ai programmi ordinari. Solo per dispositivi che si interrompono se non ricevono risposta in pochi millisecondi |
| Pagine | Memoria che il driver può occupare |
| Tempo di risposta | Limite per prepararsi e per rispondere ai controlli |

La dichiarazione **non concede nulla da sola**. Il gestore la controlla e assegna solo ciò che contiene; il kernel verifica ogni richiesta del driver.

## Ciclo di vita

1. Il gestore sceglie il driver più adatto: un modello preciso prevale su una classe.
2. Avvia il driver e gli consegna un handle revocabile del dispositivo.
3. Il driver prepara il dispositivo e risponde `READY` entro il tempo dichiarato.
4. Il gestore gli inoltra i client e controlla periodicamente che risponda.
5. Quando il driver si interrompe o viene fermato, il kernel ripristina il dispositivo. Il gestore revoca gli handle e avvia un nuovo driver.

Quando il gestore stesso si chiude, prima chiude i canali dei driver, che hanno un secondo per lasciare il dispositivo in ordine; poi ferma quelli rimasti.

L'attesa prima di ogni riavvio cresce. Alla quinta interruzione ravvicinata il gestore rinuncia e lo comunica, come il [gestore dei servizi](../services/gestore-dei-servizi.md). Chi usava il dispositivo riceve `Closed`, chiede un nuovo canale e ripete la richiesta.

## Dispositivi collegati e tolti

Una scheda che si può togliere a computer acceso arriva al gestore solo dopo l'[autorizzazione](autorizzazione-delle-schede.md): fino ad allora non sa che esiste.

Il gestore riceve dispositivi in ogni momento, non solo all'avvio, e sceglie il driver allo stesso modo. Quando il driver è pronto lo comunica con `ADDED` al programma iniziale, insieme a un canale per usarlo. Lo comunica anche quando il driver riparte dopo un'interruzione. I servizi già in corso ricevono l'elenco aggiornato e non ripartono.

`CONNECT_FIXED` collega solo ai dispositivi presenti all'avvio: così si cerca il disco del sistema. I dischi arrivati in seguito sono [dischi esterni](../storage/dischi-esterni.md#dischi-interni-collegati-a-computer-acceso).

Se il kernel segnala che un dispositivo va lasciato, il gestore non accetta altri client e chiude il canale del driver. Dopo 5 secondi lo ferma. Poi lo dimentica e lo comunica con `REMOVED`. Un driver che si interrompe perché il dispositivo è stato tolto non viene riavviato.

`RELEASE`, con il numero dato al dispositivo in `ADD_DEVICE`, chiede di lasciarlo allo stesso modo, senza che venga tolto. `ADDED`, `REMOVED` e `CONNECTED` riportano lo stesso numero.

Il programma iniziale scrive le due operazioni nel [registro](../services/registro-delle-operazioni.md).

## Sospensione del computer

Con `SUSPEND` il programma iniziale chiede di fermare tutti i driver. Il gestore lo inoltra a ognuno, attende al massimo 5 secondi, ferma quelli rimasti e risponde `SUSPENDED`. Fino a `RESUME` non avvia nulla, e queste chiusure non contano come interruzioni. I motivi sono nella [decisione 0286](../decisions/0286-sospensione-in-memoria.md).

`SUSPEND` consegna al driver un canale. Un driver che realizza `save` e `restore` vi mette i propri client, con al massimo un handle e 24 byte ciascuno. Il gestore non li legge: conserva il canale e lo consegna, con `DEVICE`, al driver successivo. Lo fanno i driver dei dischi, così i volumi restano aperti. I client degli altri vedono chiudersi il canale, come dopo un'interruzione.

## Scrivere un driver

Un driver realizza `Driver` di `drivers/nova-driver`: una funzione prepara il dispositivo, l'altra esegue una richiesta. Una terza, facoltativa, libera ciò che apparteneva a un client uscito. La libreria gestisce controlli, client e chiusura. `drivers/nova-random-driver` è l'esempio completo.

- Una richiesta errata riceve una risposta che lo dice. Un errore della funzione significa che il dispositivo non è più affidabile: il driver termina e viene riavviato.
- Ogni attesa del dispositivo ha un limite, più breve del tempo di risposta dichiarato.
- Le richieste arrivano una alla volta. Un driver può rispondere più tardi e nel frattempo servire gli altri client: chi attende non viene ascoltato fino alla risposta.
- Un driver può accettare più protocolli e chiudere il canale di un client, per esempio quando il suo disco viene tolto.

## Driver disponibili

| Driver | Dispositivo | Ambiente | Stato |
|---|---|---|---|
| `nova-random-driver` | Generatore di numeri casuali VirtIO 1.x (`1af4:1044`) | QEMU 8.2, macchina Q35 | Richieste, interruzione, blocco e riavvio provati |

## Prove

Su Linux: dichiarazioni valide, errate e incompatibili, scelta del driver.

In QEMU, scenario `driver`:

- due client chiedono numeri casuali al driver vero, anche con richieste errate;
- un driver che si interrompe con un errore e uno che si blocca vengono sostituiti: tutte le richieste riescono, ripetendo quella interrotta;
- driver che non partono, non rispondono o usano memoria non dichiarata vengono abbandonati;
- dopo ogni chiusura il dispositivo è di nuovo libero e, alla fine, nessuna pagina manca.

Nello scenario `portatile` ci sono altri 24 dispositivi senza driver, come in un computer vero: rete, USB e dischi partono lo stesso.

Riesce anche con il kernel ottimizzato e con 1 e 8 processori. Senza i controlli periodici, o concedendo sempre l'accesso alla memoria, la prova fallisce.

## Limiti attuali

- Al massimo 64 dispositivi, 12 driver diversi e 16 attivi insieme.
- Se più dispositivi usano lo stesso driver, un client li distingue solo per ordine.
- La dichiarazione non è firmata: provenienza, firmware e dipendenze arriveranno con i pacchetti.
- Un servizio escluso all'avvio perché mancava il suo dispositivo parte solo al riavvio del computer. Riguarda lo schermo: rete, audio, dischi esterni e input ricevono i dispositivi anche in seguito.
- Alla sospensione un driver termina sempre: non può conservare lo stato del dispositivo.
- Mancano driver nel kernel.
