# Data e ora del computer

Il servizio `orologio` permette a un amministratore di regolare la data, a mano o da un server in rete. Vale per tutti gli utenti. Le scelte e i motivi sono nelle decisioni [0177](../decisions/0177-data-e-ora.md) e [0282](../decisions/0282-data-e-ora-dalla-rete.md). Come si usa: [Impostazioni, Data e ora](../apps/impostazioni.md#data-e-ora).

| Parte | Compito |
|---|---|
| `services/nova-clock-protocol` | Messaggi, calcolo della correzione e formato del file; si prova su Linux |
| `services/nova-clock-service` | Il servizio, unico a poter correggere la data e ad avere la cartella `orologio` |
| `services/nova-clock-client` | Accesso al servizio |
| `services/nova-network-time` | Il servizio `ora-di-rete`: chiede l'ora ai server scelti e la propone a `orologio` |
| `network/nova-nts` | Il protocollo NTS: accordo sulle chiavi, domanda e verifica della risposta; si prova su Linux |

## Come funziona

All'avvio il kernel riceve la data dal firmware, che la legge dall'orologio del computer. Il servizio aggiunge a questa data una **correzione** in secondi, con la chiamata `CorrectDate`. L'orologio del computer non viene mai modificato.

1. Le Impostazioni ottengono dal servizio delle identità un biglietto, in cambio della password di un amministratore.
2. Il servizio `orologio` controlla il biglietto e consegna un canale che vale 5 minuti.
3. La nuova correzione si salva in `orologio/correzione.txt`, poi si applica. Entrambe le operazioni sostituiscono quella precedente.
4. Il programma iniziale riceve un avviso e ripete l'aspetto a tutti i programmi: la barra e l'aspetto automatico seguono subito la nuova data.

A ogni avvio, o se riparte dopo un'interruzione, il servizio applica la correzione salvata. Un file alterato si conserva come `correzione.alterato`, compare nel registro delle operazioni e la data torna quella del computer.

## Ora dalla rete

All'inizio è **spenta**: nessun server viene contattato e nessuno è suggerito. Un amministratore scrive da uno a tre nomi nella pagina Data e ora.

1. `ora-di-rete` legge da `orologio` i server scelti. Con ognuno stabilisce una connessione TLS 1.3 alla porta 4460, ne controlla il certificato e concorda le chiavi.
2. Chiede l'ora con un messaggio NTP alla porta 123 UDP. La risposta vale solo se è firmata con quelle chiavi e riguarda quella domanda.
3. Più della metà dei server scelti deve dire la stessa ora, entro 2 secondi.
4. Propone la differenza a `orologio`, che la rifiuta se la data cambierebbe in tutto più di 24 ore da quando un amministratore ha scelto il server.

Non esiste un ripiego su NTP senza firma. Se un passaggio non riesce, la data resta quella che c'era, la pagina dice perché e il servizio riprova da solo: dopo 10 secondi, poi sempre più di rado, fino a un'ora. Se riesce, richiede l'ora ogni quattro ore.

| La pagina dice | Che cosa è successo |
|---|---|
| Il server non risponde | Rete assente, nome sconosciuto o porte bloccate |
| Chi risponde non dimostra di essere il server scelto | Certificato di un altro sito, di un'autorità sconosciuta o [revocato](../network/connessioni-cifrate.md#certificati-revocati) |
| La data del computer è troppo lontana | Il certificato risulta scaduto o non ancora valido: la prima volta serve regolarla a mano |
| Qualcuno ha cambiato la risposta | La firma non corrisponde |
| I server non dicono la stessa ora | Nessuna maggioranza |
| Lontana più di un giorno | Salto troppo grande |

`orologio` conserva i server in `orologio/rete.txt`. Un file alterato diventa `rete.alterato`, e la funzione resta spenta.

Una rete che usa una propria autorità può aggiungerla, in formato DER, nella cartella `autorita` del volume di sistema. Nessun programma può scriverla mentre NOVA OS è in uso.

Lo scenario `ora-di-rete` parte con l'orologio indietro di due ore e un server che non risponde. Poi sceglie un server con il certificato di un altro, uno con il certificato revocato, uno la cui risposta viene cambiata lungo il percorso e uno avanti di 30 giorni: la data non cambia mai. L'ultimo server dà l'ora giusta, e la barra passa dalle 10:30 alle 12:30.

## Diritti

| Chi | Che cosa può fare |
|---|---|
| Qualsiasi programma | Leggere la data |
| Sessione, Impostazioni | Sapere se è stata regolata |
| Chi presenta un biglietto di amministratore | Regolarla, dal 2020 al 2099, tornare a quella del computer, scegliere i server |
| `ora-di-rete` | Proporre una correzione, entro il limite di 24 ore |

Nel kernel serve l'handle dell'intero computer con il diritto di scrittura, che riceve solo questo servizio. Il tempo trascorso dall'avvio, usato per attese e scadenze, non cambia mai: regolare la data non allunga un permesso temporaneo né un blocco dopo troppe password errate.

Ogni modifica compare nel [registro delle operazioni](registro-delle-operazioni.md) con il nome dell'amministratore.

## Limiti

- L'ora dalla rete è provata con un server simulato, mai con uno vero. Ha la precisione di un secondo, e richiede un server che offra NTS: molti non lo fanno.
- Chi ritarda le risposte lungo il percorso può causare un errore di un secondo e mezzo al massimo.
- Se un altro sistema cambia l'orologio del computer, per esempio Windows quando inizia l'ora legale, la correzione va scelta di nuovo.
- Finché il servizio non è partito, all'inizio dell'avvio, il registro delle operazioni usa ancora la data del computer.
- Le copie di sicurezza scadono secondo la data: una scelta per errore molto avanti le fa considerare vecchie. L'ultima completa resta sempre.
